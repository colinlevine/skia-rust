/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.10 (`modules/skparagraph/` core files) delegating all Skia
// style, FontArguments, FontCollection, TypefaceFontProvider, ParagraphCache, and
// OneLineShaper logic to safe Rust (`skia-rs-paragraph-core` via
// `skia-rs-ffi/src/paragraph_core.rs`).

#include "include/core/SkColor.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/skparagraph/include/DartTypes.h"
#include "modules/skparagraph/include/FontArguments.h"
#include "modules/skparagraph/include/FontCollection.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/ParagraphCache.h"
#include "modules/skparagraph/include/ParagraphStyle.h"
#include "modules/skparagraph/include/TextShadow.h"
#include "modules/skparagraph/include/TextStyle.h"
#include "modules/skparagraph/include/TypefaceFontProvider.h"
#include "modules/skparagraph/src/Iterators.h"
#include "modules/skparagraph/src/OneLineShaper.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skparagraph/src/Run.h"
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkStringUtils.h"
#include "src/core/SkUTF.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <unordered_set>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// Rust FFI declarations (`skia-rs-ffi/src/paragraph_core.rs`)
// ============================================================================

extern "C" {

struct SkiaRsParaBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaU64s {
    uint64_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaRange {
    size_t start;
    size_t end;
};

struct SkiaRsParaRanges {
    SkiaRsParaRange* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaSlice {
    const uint8_t* ptr;
    size_t len;
};

struct SkiaRsParaFontStyle {
    int32_t weight;
    int32_t width;
    uint8_t slant;
};

struct SkiaRsParaVariationCoord {
    uint32_t axis;
    float value;
};

struct SkiaRsParaPaletteOverride {
    uint16_t index;
    uint32_t color;
};

struct SkiaRsParaFontArgsView {
    bool has_args;
    int32_t collection_index;
    const SkiaRsParaVariationCoord* coords_ptr;
    size_t coords_len;
    int32_t palette_index;
    const SkiaRsParaPaletteOverride* overrides_ptr;
    size_t overrides_len;
};

struct SkiaRsParaTextShadow {
    uint32_t color;
    float offset_x;
    float offset_y;
    double blur_sigma;
};

struct SkiaRsParaDecoration {
    uint32_t dec_type;
    uint32_t mode;
    uint32_t color;
    uint32_t style;
    float thickness_multiplier;
};

struct SkiaRsParaFontFeatureView {
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t value;
};

struct SkiaRsParaPlaceholderStyle {
    float width;
    float height;
    uint8_t alignment;
    uint8_t baseline;
    float baseline_offset;
};

struct SkiaRsParaStrutStyleView {
    const SkiaRsParaSlice* families_ptr;
    size_t families_len;
    SkiaRsParaFontStyle font_style;
    float font_size;
    float height;
    float leading;
    bool force_height;
    bool enabled;
    bool height_override;
    bool half_leading;
};

struct SkiaRsParaTextStyleView {
    bool is_placeholder;
    uint32_t color;
    SkiaRsParaDecoration decoration;
    SkiaRsParaFontStyle font_style;
    const SkiaRsParaSlice* families_ptr;
    size_t families_len;
    float letter_spacing;
    float word_spacing;
    float height;
    bool height_override;
    bool half_leading;
    float baseline_shift;
    float font_size;
    uint8_t edging;
    uint8_t hinting;
    bool subpixel;
    const uint8_t* locale_ptr;
    size_t locale_len;
    bool has_foreground;
    bool has_background;
    const SkiaRsParaTextShadow* shadows_ptr;
    size_t shadows_len;
    const SkiaRsParaFontFeatureView* features_ptr;
    size_t features_len;
    SkiaRsParaFontArgsView font_args;
};

struct SkiaRsParaStrutDefaults {
    SkiaRsParaFontStyle font_style;
    float font_size;
    float height;
    float leading;
    bool force_height;
    bool height_override;
    bool half_leading;
    bool enabled;
};

struct SkiaRsParaStyleDefaults {
    uint8_t text_align;
    uint8_t text_direction;
    size_t lines_limit;
    float height;
    uint32_t text_height_behavior;
    bool hinting_is_on;
    bool replace_tab_characters;
    bool fake_missing_font_styles;
};

struct SkiaRsParaCacheBlockView {
    size_t range_start;
    size_t range_end;
    SkiaRsParaTextStyleView style;
};

struct SkiaRsParaCachePlaceholderView {
    size_t range_start;
    size_t range_end;
    SkiaRsParaPlaceholderStyle style;
    SkiaRsParaTextStyleView text_style;
};

struct SkiaRsParaCacheKeyView {
    const uint8_t* text_ptr;
    size_t text_len;
    const SkiaRsParaCachePlaceholderView* placeholders_ptr;
    size_t placeholders_len;
    const SkiaRsParaCacheBlockView* blocks_ptr;
    size_t blocks_len;
    uint8_t text_direction;
    bool replace_tab_characters;
    bool fake_missing_font_styles;
    bool letter_spacing_by_css_spec;
    SkiaRsParaStrutStyleView strut_style;
};

struct SkiaRsParaCacheStats {
    int32_t total_requests;
    int32_t cache_misses;
    int32_t hash_misses;
};

struct SkiaRsParaEmojiCallbacks {
    void* ctx;
    bool (*is_emoji)(void*, int32_t);
    bool (*is_emoji_component)(void*, int32_t);
    bool (*is_regional_indicator)(void*, int32_t);
};

struct SkiaRsParaRunShapingView {
    size_t current_text_start;
    size_t run_text_start;
    size_t run_text_end;
    bool left_to_right;
    const uint16_t* glyphs_ptr;
    size_t glyphs_len;
    const uint32_t* cluster_indexes_ptr;
    size_t cluster_indexes_len;
    const uint32_t* code_unit_props_ptr;
    size_t code_unit_props_len;
};

struct SkiaRsParaUnresolvedPair {
    SkiaRsParaRange text;
    SkiaRsParaRange glyphs;
};

struct SkiaRsParaFillGapsOut {
    SkiaRsParaRange* updated_texts_ptr;
    size_t updated_texts_len;
    size_t updated_texts_cap;
    SkiaRsParaUnresolvedPair* resolved_ptr;
    size_t resolved_len;
    size_t resolved_cap;
};

struct SkiaRsParaFinishBlockIn {
    bool has_run;
    size_t run_size;
    SkiaRsParaRange text;
    SkiaRsParaRange glyphs;
    size_t source_index;
    bool from_unresolved;
};

struct SkiaRsParaFinishItemOut {
    size_t source_index;
    bool from_unresolved;
    SkiaRsParaRange text;
    SkiaRsParaRange glyphs;
    bool is_fully_resolved;
    bool has_run;
};

struct SkiaRsParaFinishPlanOut {
    size_t added_unresolved_glyphs;
    SkiaRsParaRanges unresolved_ranges;
    SkiaRsParaFinishItemOut* items_ptr;
    size_t items_len;
    size_t items_cap;
};

struct SkiaRsParaShaperFeature {
    uint32_t tag;
    uint32_t value;
    size_t start;
    size_t end;
};

struct SkiaRsParaShaperFeatures {
    SkiaRsParaShaperFeature* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaBidiRegion {
    size_t start;
    size_t end;
    uint8_t level;
};

struct SkiaRsParaPlaceholderRegion {
    SkiaRsParaRange text_before;
    SkiaRsParaRange range;
};

struct SkiaRsParaShapingStep {
    bool is_placeholder;
    size_t start_or_ph_idx;
    size_t end;
    uint8_t bidi_level;
};

struct SkiaRsParaShapingSteps {
    SkiaRsParaShapingStep* ptr;
    size_t len;
    size_t cap;
};

struct FaceCacheCore;
struct VariationCacheCore;
struct FallbackCacheCore;
struct ParagraphCacheCore;
struct FallbackBlockScanner;

void skia_rs_para_core_free_bytes(SkiaRsParaBytes buf);
void skia_rs_para_core_free_u64s(SkiaRsParaU64s buf);
void skia_rs_para_core_free_ranges(SkiaRsParaRanges buf);

SkiaRsParaStrutDefaults skia_rs_para_core_strut_defaults();
SkiaRsParaStyleDefaults skia_rs_para_core_paragraph_style_defaults();
uint8_t skia_rs_para_core_effective_align(uint8_t align, uint8_t direction);
bool skia_rs_para_core_utf16_to_utf8(const uint16_t* ptr, size_t len, SkiaRsParaBytes* out);
bool skia_rs_para_core_text_shadow_eq(SkiaRsParaTextShadow a, SkiaRsParaTextShadow b);
bool skia_rs_para_core_text_shadow_has_shadow(SkiaRsParaTextShadow s);
bool skia_rs_para_core_placeholder_style_equals(SkiaRsParaPlaceholderStyle a,
                                                SkiaRsParaPlaceholderStyle b);
bool skia_rs_para_core_text_style_equals(const SkiaRsParaTextStyleView* a,
                                         const SkiaRsParaTextStyleView* b,
                                         bool fg_eq,
                                         bool bg_eq);
bool skia_rs_para_core_text_style_equals_by_fonts(const SkiaRsParaTextStyleView* a,
                                                  const SkiaRsParaTextStyleView* b);
bool skia_rs_para_core_text_style_match_one_attribute(uint8_t style_type,
                                                      const SkiaRsParaTextStyleView* a,
                                                      const SkiaRsParaTextStyleView* b,
                                                      bool fg_eq,
                                                      bool bg_eq);
void skia_rs_para_core_text_style_adjust_metrics(float ascent,
                                                 float descent,
                                                 float leading,
                                                 float font_size,
                                                 float height,
                                                 bool height_override,
                                                 bool half_leading,
                                                 float baseline_shift,
                                                 float* out_ascent,
                                                 float* out_descent);

bool skia_rs_para_core_font_args_eq(const SkiaRsParaFontArgsView* a,
                                    const SkiaRsParaFontArgsView* b);
size_t skia_rs_para_core_font_args_hash(const SkiaRsParaFontArgsView* a);

size_t skia_rs_para_core_font_manager_order(bool has_dynamic,
                                            bool has_asset,
                                            bool has_test,
                                            bool has_default,
                                            bool enable_font_fallback,
                                            uint8_t* out_slots);

FaceCacheCore* skia_rs_para_core_face_cache_new();
void skia_rs_para_core_face_cache_free(FaceCacheCore* cache);
bool skia_rs_para_core_face_cache_find(const FaceCacheCore* cache,
                                       const SkiaRsParaSlice* families_ptr,
                                       size_t families_len,
                                       SkiaRsParaFontStyle font_style,
                                       const SkiaRsParaFontArgsView* font_args,
                                       SkiaRsParaU64s* out_handles);
bool skia_rs_para_core_face_cache_insert_if_absent(FaceCacheCore* cache,
                                                   const SkiaRsParaSlice* families_ptr,
                                                   size_t families_len,
                                                   SkiaRsParaFontStyle font_style,
                                                   const SkiaRsParaFontArgsView* font_args,
                                                   const uint64_t* handles_ptr,
                                                   size_t handles_len,
                                                   SkiaRsParaU64s* out_canonical);
void skia_rs_para_core_face_cache_reset(FaceCacheCore* cache, SkiaRsParaU64s* out_drained);

VariationCacheCore* skia_rs_para_core_variation_cache_new();
void skia_rs_para_core_variation_cache_free(VariationCacheCore* cache);
bool skia_rs_para_core_variation_cache_find(const VariationCacheCore* cache,
                                            uint32_t typeface_id,
                                            const SkiaRsParaFontArgsView* font_args,
                                            uint64_t* out_handle);
bool skia_rs_para_core_variation_cache_insert_if_absent(VariationCacheCore* cache,
                                                        uint32_t typeface_id,
                                                        const SkiaRsParaFontArgsView* font_args,
                                                        uint64_t handle,
                                                        uint64_t* out_canonical);
void skia_rs_para_core_variation_cache_reset(VariationCacheCore* cache,
                                             SkiaRsParaU64s* out_drained);

FallbackCacheCore* skia_rs_para_core_fallback_cache_new();
void skia_rs_para_core_fallback_cache_free(FallbackCacheCore* cache);
bool skia_rs_para_core_fallback_cache_find(FallbackCacheCore* cache,
                                           int32_t unicode,
                                           bool emoji,
                                           bool has_family,
                                           const uint8_t* family_ptr,
                                           size_t family_len,
                                           SkiaRsParaFontStyle font_style,
                                           const uint8_t* locale_ptr,
                                           size_t locale_len,
                                           uint64_t* out_handle);
bool skia_rs_para_core_fallback_cache_insert_if_absent(FallbackCacheCore* cache,
                                                       int32_t unicode,
                                                       bool emoji,
                                                       bool has_family,
                                                       const uint8_t* family_ptr,
                                                       size_t family_len,
                                                       SkiaRsParaFontStyle font_style,
                                                       const uint8_t* locale_ptr,
                                                       size_t locale_len,
                                                       uint64_t handle,
                                                       uint64_t* out_canonical,
                                                       bool* out_has_evicted,
                                                       uint64_t* out_evicted);
void skia_rs_para_core_fallback_cache_reset(FallbackCacheCore* cache, SkiaRsParaU64s* out_drained);

bool skia_rs_para_core_css3_match_best_index(SkiaRsParaFontStyle pattern,
                                             const SkiaRsParaFontStyle* candidates_ptr,
                                             size_t candidates_len,
                                             size_t* out_index);

ParagraphCacheCore* skia_rs_para_core_cache_new();
void skia_rs_para_core_cache_free(ParagraphCacheCore* cache);
void skia_rs_para_core_cache_turn_on(ParagraphCacheCore* cache, bool value);
bool skia_rs_para_core_cache_is_on(const ParagraphCacheCore* cache);
int32_t skia_rs_para_core_cache_count(const ParagraphCacheCore* cache);
SkiaRsParaCacheStats skia_rs_para_core_cache_stats(const ParagraphCacheCore* cache);
void skia_rs_para_core_cache_reset(ParagraphCacheCore* cache, SkiaRsParaU64s* out_drained);
bool skia_rs_para_core_cache_is_possibly_text_editing(const ParagraphCacheCore* cache,
                                                      const uint8_t* text_ptr,
                                                      size_t text_len);
bool skia_rs_para_core_cache_find(ParagraphCacheCore* cache,
                                  const SkiaRsParaCacheKeyView* key_view,
                                  uint64_t* out_handle);
uint8_t skia_rs_para_core_cache_prepare_update(ParagraphCacheCore* cache,
                                               const SkiaRsParaCacheKeyView* key_view);
void skia_rs_para_core_cache_insert(ParagraphCacheCore* cache,
                                    const SkiaRsParaCacheKeyView* key_view,
                                    uint64_t handle,
                                    bool* out_has_evicted,
                                    uint64_t* out_evicted);

int32_t skia_rs_para_core_ols_get_emoji_sequence_start(const uint8_t* bytes_ptr,
                                                       size_t bytes_len,
                                                       SkiaRsParaEmojiCallbacks cbs,
                                                       size_t* out_consumed);
SkiaRsParaRange skia_rs_para_core_ols_normalize_text_range(const SkiaRsParaRunShapingView* view,
                                                           SkiaRsParaRange glyph_range);
SkiaRsParaRange skia_rs_para_core_ols_clustered_text(const SkiaRsParaRunShapingView* view,
                                                     SkiaRsParaRange* glyphs_io);
void skia_rs_para_core_ols_sort_out_glyphs(const SkiaRsParaRunShapingView* view,
                                           SkiaRsParaRanges* out_ranges);
uint8_t skia_rs_para_core_ols_merge_or_append_unresolved(const SkiaRsParaRunShapingView* view,
                                                         SkiaRsParaRange glyph_range,
                                                         size_t current_run_index,
                                                         bool last_has_same_run,
                                                         SkiaRsParaRange last_text,
                                                         SkiaRsParaRange last_glyphs,
                                                         SkiaRsParaRange* out_text,
                                                         SkiaRsParaRange* out_glyphs);
uint8_t skia_rs_para_core_ols_commit_decision(size_t old_unresolved_count,
                                              size_t new_unresolved_count,
                                              SkiaRsParaRange run_text_range,
                                              bool has_last,
                                              SkiaRsParaRange last_unresolved_text);
void skia_rs_para_core_ols_fill_gaps(SkiaRsParaRange run_text_range,
                                     size_t run_size,
                                     bool left_to_right,
                                     const SkiaRsParaUnresolvedPair* pairs_ptr,
                                     size_t pairs_len,
                                     SkiaRsParaFillGapsOut* out);
void skia_rs_para_core_ols_free_fill_gaps(SkiaRsParaFillGapsOut out);
void skia_rs_para_core_ols_plan_finish(size_t block_text_start,
                                       const SkiaRsParaFinishBlockIn* resolved_ptr,
                                       size_t resolved_len,
                                       const SkiaRsParaFinishBlockIn* unresolved_ptr,
                                       size_t unresolved_len,
                                       SkiaRsParaFinishPlanOut* out);
void skia_rs_para_core_ols_free_finish_plan(SkiaRsParaFinishPlanOut out);
void skia_rs_para_core_ols_compute_fake_font_style(bool fake_missing_font_styles,
                                                   SkiaRsParaFontStyle wanted,
                                                   SkiaRsParaFontStyle actual,
                                                   bool* out_fake_bold,
                                                   float* out_skew_x);
void skia_rs_para_core_ols_free_features(SkiaRsParaShaperFeatures f);
void skia_rs_para_core_ols_build_block_features(SkiaRsParaRange block_range,
                                                const SkiaRsParaFontFeatureView* feats_ptr,
                                                size_t feats_len,
                                                float letter_spacing,
                                                SkiaRsParaShaperFeatures* out);
void skia_rs_para_core_ols_adjust_features(const SkiaRsParaShaperFeature* feats_ptr,
                                           size_t feats_len,
                                           SkiaRsParaRange unresolved_range,
                                           SkiaRsParaShaperFeatures* out);
void skia_rs_para_core_ols_plan_shaping_regions(const SkiaRsParaPlaceholderRegion* ph_ptr,
                                                size_t ph_len,
                                                const SkiaRsParaBidiRegion* bidi_ptr,
                                                size_t bidi_len,
                                                SkiaRsParaShapingSteps* out);
void skia_rs_para_core_ols_free_shaping_steps(SkiaRsParaShapingSteps s);
FallbackBlockScanner* skia_rs_para_core_ols_scanner_new();
void skia_rs_para_core_ols_scanner_free(FallbackBlockScanner* s);
uint8_t skia_rs_para_core_ols_scanner_next(FallbackBlockScanner* scanner,
                                           const uint8_t* bytes_ptr,
                                           size_t bytes_len,
                                           SkiaRsParaEmojiCallbacks cbs,
                                           int32_t* out_cp);
bool skia_rs_para_core_ols_scanner_mark_typeface(FallbackBlockScanner* scanner,
                                                 uint32_t typeface_id);

}  // extern "C"

static_assert(sizeof(SkFontArguments::VariationPosition::Coordinate) ==
              sizeof(SkiaRsParaVariationCoord));
static_assert(offsetof(SkFontArguments::VariationPosition::Coordinate, axis) ==
              offsetof(SkiaRsParaVariationCoord, axis));
static_assert(offsetof(SkFontArguments::VariationPosition::Coordinate, value) ==
              offsetof(SkiaRsParaVariationCoord, value));
static_assert(sizeof(SkFontArguments::Palette::Override) == sizeof(SkiaRsParaPaletteOverride));
static_assert(offsetof(SkFontArguments::Palette::Override, index) ==
              offsetof(SkiaRsParaPaletteOverride, index));
static_assert(offsetof(SkFontArguments::Palette::Override, color) ==
              offsetof(SkiaRsParaPaletteOverride, color));
static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));

namespace {

#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
const char* kColorEmojiFontMac = "Apple Color Emoji";
#else
const char* kColorEmojiLocale = "und-Zsye";
#endif

thread_local SkiaRsParaFontArgsView* gFontArgsCapture = nullptr;

inline SkiaRsParaFontStyle toRsFontStyle(const SkFontStyle& fs) {
    return SkiaRsParaFontStyle{fs.weight(), fs.width(), static_cast<uint8_t>(fs.slant())};
}

inline SkiaRsParaTextShadow toRsShadow(const skia::textlayout::TextShadow& s) {
    return SkiaRsParaTextShadow{s.fColor, s.fOffset.fX, s.fOffset.fY, s.fBlurSigma};
}

inline SkiaRsParaDecoration toRsDecoration(const skia::textlayout::Decoration& d) {
    return SkiaRsParaDecoration{
            static_cast<uint32_t>(d.fType),
            static_cast<uint32_t>(d.fMode),
            d.fColor,
            static_cast<uint32_t>(d.fStyle),
            d.fThicknessMultiplier,
    };
}

inline SkiaRsParaPlaceholderStyle toRsPlaceholderStyle(
        const skia::textlayout::PlaceholderStyle& p) {
    return SkiaRsParaPlaceholderStyle{
            p.fWidth,
            p.fHeight,
            static_cast<uint8_t>(p.fAlignment),
            static_cast<uint8_t>(p.fBaseline),
            p.fBaselineOffset,
    };
}

inline SkiaRsParaFontArgsView extractFontArgsView(const skia::textlayout::FontArguments& args) {
    SkiaRsParaFontArgsView view{};
    SkiaRsParaFontArgsView* prev = gFontArgsCapture;
    gFontArgsCapture = &view;
    (void)args.CloneTypeface(nullptr);
    gFontArgsCapture = prev;
    return view;
}

inline SkiaRsParaFontArgsView extractOptFontArgsView(
        const std::optional<skia::textlayout::FontArguments>& optArgs) {
    if (!optArgs.has_value()) {
        SkiaRsParaFontArgsView empty{};
        empty.has_args = false;
        return empty;
    }
    return extractFontArgsView(optArgs.value());
}

inline std::vector<SkiaRsParaSlice> makeFamilySlices(const std::vector<SkString>& families) {
    std::vector<SkiaRsParaSlice> slices;
    slices.reserve(families.size());
    for (const SkString& f : families) {
        slices.push_back(
                SkiaRsParaSlice{reinterpret_cast<const uint8_t*>(f.c_str()), f.size()});
    }
    return slices;
}

inline uint64_t typefaceToHandle(const sk_sp<SkTypeface>& tf) {
    return static_cast<uint64_t>(reinterpret_cast<uintptr_t>(tf.get()));
}

inline SkTypeface* handleToTypeface(uint64_t h) {
    return reinterpret_cast<SkTypeface*>(static_cast<uintptr_t>(h));
}

// Holds temporary backing buffers needed to present a TextStyle as SkiaRsParaTextStyleView.
struct TextStyleViewStorage {
    std::vector<SkiaRsParaSlice> families;
    std::vector<SkiaRsParaTextShadow> shadows;
    std::vector<skia::textlayout::FontFeature> featuresOwned;
    std::vector<SkiaRsParaFontFeatureView> featureViews;
    SkString localeOwned;
    SkiaRsParaTextStyleView view{};

    void populateFromPublic(const skia::textlayout::TextStyle& ts,
                            float rawHeight,
                            bool heightOverride,
                            const std::vector<skia::textlayout::TextShadow>* directShadows,
                            const std::vector<skia::textlayout::FontFeature>* directFeatures) {
        families = makeFamilySlices(ts.getFontFamilies());
        if (directShadows) {
            shadows.reserve(directShadows->size());
            for (const auto& s : *directShadows) {
                shadows.push_back(toRsShadow(s));
            }
        } else {
            auto tmpShadows = ts.getShadows();
            shadows.reserve(tmpShadows.size());
            for (const auto& s : tmpShadows) {
                shadows.push_back(toRsShadow(s));
            }
        }
        const std::vector<skia::textlayout::FontFeature>* featsPtr = directFeatures;
        if (!featsPtr) {
            featuresOwned = ts.getFontFeatures();
            featsPtr = &featuresOwned;
        }
        featureViews.reserve(featsPtr->size());
        for (const auto& ff : *featsPtr) {
            featureViews.push_back(SkiaRsParaFontFeatureView{
                    reinterpret_cast<const uint8_t*>(ff.fName.c_str()),
                    ff.fName.size(),
                    ff.fValue,
            });
        }
        localeOwned = ts.getLocale();
        view.is_placeholder = ts.isPlaceholder();
        view.color = ts.getColor();
        view.decoration = toRsDecoration(ts.getDecoration());
        view.font_style = toRsFontStyle(ts.getFontStyle());
        view.families_ptr = families.data();
        view.families_len = families.size();
        view.letter_spacing = ts.getLetterSpacing();
        view.word_spacing = ts.getWordSpacing();
        view.height = rawHeight;
        view.height_override = heightOverride;
        view.half_leading = ts.getHalfLeading();
        view.baseline_shift = ts.getBaselineShift();
        view.font_size = ts.getFontSize();
        view.edging = static_cast<uint8_t>(ts.getFontEdging());
        view.hinting = static_cast<uint8_t>(ts.getFontHinting());
        view.subpixel = ts.getSubpixel();
        view.locale_ptr = reinterpret_cast<const uint8_t*>(localeOwned.c_str());
        view.locale_len = localeOwned.size();
        view.has_foreground = ts.hasForeground();
        view.has_background = ts.hasBackground();
        view.shadows_ptr = shadows.data();
        view.shadows_len = shadows.size();
        view.features_ptr = featureViews.data();
        view.features_len = featureViews.size();
        view.font_args = extractOptFontArgsView(ts.getFontArguments());
    }
};

static bool cbIsEmoji(void* ctx, int32_t cp) {
    return static_cast<SkUnicode*>(ctx)->isEmoji(cp);
}

static bool cbIsEmojiComponent(void* ctx, int32_t cp) {
    return static_cast<SkUnicode*>(ctx)->isEmojiComponent(cp);
}

static bool cbIsRegionalIndicator(void* ctx, int32_t cp) {
    return static_cast<SkUnicode*>(ctx)->isRegionalIndicator(cp);
}

inline SkiaRsParaEmojiCallbacks makeEmojiCallbacks(SkUnicode* unicode) {
    return SkiaRsParaEmojiCallbacks{
            unicode,
            cbIsEmoji,
            cbIsEmojiComponent,
            cbIsRegionalIndicator,
    };
}

}  // namespace

// ============================================================================
// 1. FontArguments (`modules/skparagraph/src/FontArguments.cpp`)
// ============================================================================

namespace std {

size_t hash<skia::textlayout::FontArguments>::operator()(
        const skia::textlayout::FontArguments& args) const {
    SkiaRsParaFontArgsView view{
            true,
            args.fCollectionIndex,
            reinterpret_cast<const SkiaRsParaVariationCoord*>(args.fCoordinates.data()),
            args.fCoordinates.size(),
            args.fPaletteIndex,
            reinterpret_cast<const SkiaRsParaPaletteOverride*>(args.fPaletteOverrides.data()),
            args.fPaletteOverrides.size(),
    };
    return skia_rs_para_core_font_args_hash(&view);
}

}  // namespace std

namespace skia {
namespace textlayout {

FontArguments::FontArguments(const SkFontArguments& args)
        : fCollectionIndex(args.getCollectionIndex())
        , fCoordinates(args.getVariationDesignPosition().coordinates,
                       args.getVariationDesignPosition().coordinates +
                               args.getVariationDesignPosition().coordinateCount)
        , fPaletteIndex(args.getPalette().index)
        , fPaletteOverrides(args.getPalette().overrides,
                            args.getPalette().overrides + args.getPalette().overrideCount) {}

bool operator==(const FontArguments& a, const FontArguments& b) {
    SkiaRsParaFontArgsView va{
            true,
            a.fCollectionIndex,
            reinterpret_cast<const SkiaRsParaVariationCoord*>(a.fCoordinates.data()),
            a.fCoordinates.size(),
            a.fPaletteIndex,
            reinterpret_cast<const SkiaRsParaPaletteOverride*>(a.fPaletteOverrides.data()),
            a.fPaletteOverrides.size(),
    };
    SkiaRsParaFontArgsView vb{
            true,
            b.fCollectionIndex,
            reinterpret_cast<const SkiaRsParaVariationCoord*>(b.fCoordinates.data()),
            b.fCoordinates.size(),
            b.fPaletteIndex,
            reinterpret_cast<const SkiaRsParaPaletteOverride*>(b.fPaletteOverrides.data()),
            b.fPaletteOverrides.size(),
    };
    return skia_rs_para_core_font_args_eq(&va, &vb);
}

bool operator!=(const FontArguments& a, const FontArguments& b) { return !(a == b); }

sk_sp<SkTypeface> FontArguments::CloneTypeface(const sk_sp<SkTypeface>& typeface) const {
    if (!typeface && gFontArgsCapture) {
        gFontArgsCapture->has_args = true;
        gFontArgsCapture->collection_index = fCollectionIndex;
        gFontArgsCapture->coords_ptr =
                reinterpret_cast<const SkiaRsParaVariationCoord*>(fCoordinates.data());
        gFontArgsCapture->coords_len = fCoordinates.size();
        gFontArgsCapture->palette_index = fPaletteIndex;
        gFontArgsCapture->overrides_ptr =
                reinterpret_cast<const SkiaRsParaPaletteOverride*>(fPaletteOverrides.data());
        gFontArgsCapture->overrides_len = fPaletteOverrides.size();
        return nullptr;
    }

    SkFontArguments::VariationPosition position{
            fCoordinates.data(),
            static_cast<int>(fCoordinates.size()),
    };

    SkFontArguments::Palette palette{
            fPaletteIndex,
            fPaletteOverrides.data(),
            static_cast<int>(fPaletteOverrides.size()),
    };

    SkFontArguments args;
    args.setCollectionIndex(fCollectionIndex);
    args.setVariationDesignPosition(position);
    args.setPalette(palette);

    return typeface->makeClone(args);
}

// ============================================================================
// 2. TextShadow (`modules/skparagraph/src/TextShadow.cpp`)
// ============================================================================

TextShadow::TextShadow() = default;

TextShadow::TextShadow(SkColor color, SkPoint offset, double blurSigma)
        : fColor(color), fOffset(offset), fBlurSigma(blurSigma) {}

bool TextShadow::operator==(const TextShadow& other) const {
    return skia_rs_para_core_text_shadow_eq(toRsShadow(*this), toRsShadow(other));
}

bool TextShadow::operator!=(const TextShadow& other) const { return !(*this == other); }

bool TextShadow::hasShadow() const {
    return skia_rs_para_core_text_shadow_has_shadow(toRsShadow(*this));
}

// ============================================================================
// 3. ParagraphStyle & StrutStyle (`modules/skparagraph/src/ParagraphStyle.cpp`)
// ============================================================================

StrutStyle::StrutStyle() {
    SkiaRsParaStrutDefaults d = skia_rs_para_core_strut_defaults();
    fFontStyle = SkFontStyle(
            d.font_style.weight, d.font_style.width, static_cast<SkFontStyle::Slant>(d.font_style.slant));
    fFontSize = d.font_size;
    fHeight = d.height;
    fLeading = d.leading;
    fForceHeight = d.force_height;
    fHeightOverride = d.height_override;
    fHalfLeading = d.half_leading;
    fEnabled = d.enabled;
}

ParagraphStyle::ParagraphStyle() {
    SkiaRsParaStyleDefaults d = skia_rs_para_core_paragraph_style_defaults();
    fTextAlign = static_cast<TextAlign>(d.text_align);
    fTextDirection = static_cast<TextDirection>(d.text_direction);
    fLinesLimit = d.lines_limit;
    fHeight = d.height;
    fTextHeightBehavior = static_cast<TextHeightBehavior>(d.text_height_behavior);
    fHintingIsOn = d.hinting_is_on;
    fReplaceTabCharacters = d.replace_tab_characters;
    fFakeMissingFontStyles = d.fake_missing_font_styles;
}

void ParagraphStyle::setSoftHyphenString(const std::u16string& value) {
    SkiaRsParaBytes out{};
    if (skia_rs_para_core_utf16_to_utf8(
                reinterpret_cast<const uint16_t*>(value.data()), value.size(), &out)) {
        fSoftHyphenString = SkString(reinterpret_cast<const char*>(out.ptr), out.len);
        skia_rs_para_core_free_bytes(out);
    } else {
        fSoftHyphenString = SkString();
    }
}

TextAlign ParagraphStyle::effective_align() const {
    return static_cast<TextAlign>(skia_rs_para_core_effective_align(
            static_cast<uint8_t>(fTextAlign), static_cast<uint8_t>(fTextDirection)));
}

// ============================================================================
// 4. TextStyle & PlaceholderStyle (`modules/skparagraph/src/TextStyle.cpp`)
// ============================================================================

const std::vector<SkString>* TextStyle::kDefaultFontFamilies =
        new std::vector<SkString>{SkString(DEFAULT_FONT_FAMILY)};

TextStyle TextStyle::cloneForPlaceholder() {
    TextStyle result;
    result.fColor = fColor;
    result.fFontSize = fFontSize;
    result.fFontFamilies = fFontFamilies;
    result.fDecoration = fDecoration;
    result.fHasBackground = fHasBackground;
    result.fHasForeground = fHasForeground;
    result.fBackground = fBackground;
    result.fForeground = fForeground;
    result.fHeightOverride = fHeightOverride;
    result.fIsPlaceholder = true;
    result.fFontFeatures = fFontFeatures;
    result.fHalfLeading = fHalfLeading;
    result.fBaselineShift = fBaselineShift;
    result.fFontArguments = fFontArguments;
    return result;
}

bool TextStyle::equals(const TextStyle& other) const {
    TextStyleViewStorage sa, sb;
    sa.populateFromPublic(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures);
    sb.populateFromPublic(other, other.fHeight, other.fHeightOverride, &other.fTextShadows, &other.fFontFeatures);
    bool fgEq = (fForeground == other.fForeground);
    bool bgEq = (fBackground == other.fBackground);
    return skia_rs_para_core_text_style_equals(&sa.view, &sb.view, fgEq, bgEq);
}

bool TextStyle::equalsByFonts(const TextStyle& that) const {
    TextStyleViewStorage sa, sb;
    sa.populateFromPublic(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures);
    sb.populateFromPublic(that, that.fHeight, that.fHeightOverride, &that.fTextShadows, &that.fFontFeatures);
    return skia_rs_para_core_text_style_equals_by_fonts(&sa.view, &sb.view);
}

bool TextStyle::matchOneAttribute(StyleType styleType, const TextStyle& other) const {
    TextStyleViewStorage sa, sb;
    sa.populateFromPublic(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures);
    sb.populateFromPublic(other, other.fHeight, other.fHeightOverride, &other.fTextShadows, &other.fFontFeatures);
    bool fgEq = (fForeground == other.fForeground);
    bool bgEq = (fBackground == other.fBackground);
    if (styleType == kNone) {
        SkASSERT(false);
        return false;
    }
    return skia_rs_para_core_text_style_match_one_attribute(
            static_cast<uint8_t>(styleType), &sa.view, &sb.view, fgEq, bgEq);
}

void TextStyle::getFontMetrics(SkFontMetrics* metrics) const {
    SkFont font(fTypeface, fFontSize);
    font.setEdging(fEdging);
    font.setSubpixel(fSubpixel);
    font.setHinting(fHinting);
    font.getMetrics(metrics);
    skia_rs_para_core_text_style_adjust_metrics(metrics->fAscent,
                                                metrics->fDescent,
                                                metrics->fLeading,
                                                fFontSize,
                                                fHeight,
                                                fHeightOverride,
                                                fHalfLeading,
                                                fBaselineShift,
                                                &metrics->fAscent,
                                                &metrics->fDescent);
}

void TextStyle::setFontArguments(const std::optional<SkFontArguments>& args) {
    if (!args) {
        fFontArguments.reset();
        return;
    }
    fFontArguments.emplace(*args);
}

bool PlaceholderStyle::equals(const PlaceholderStyle& other) const {
    return skia_rs_para_core_placeholder_style_equals(
            toRsPlaceholderStyle(*this), toRsPlaceholderStyle(other));
}

// ============================================================================
// 5. TypefaceFontProvider & TypefaceFontStyleSet
//    (`modules/skparagraph/src/TypefaceFontProvider.cpp`)
// ============================================================================

int TypefaceFontProvider::onCountFamilies() const { return fRegisteredFamilies.size(); }

void TypefaceFontProvider::onGetFamilyName(int index, SkString* familyName) const {
    SkASSERT((unsigned)index < fRegisteredFamilies.size());
    familyName->set(fFamilyNames[index]);
}

sk_sp<SkFontStyleSet> TypefaceFontProvider::onMatchFamily(const char familyName[]) const {
    if (!familyName) {
        return nullptr;
    }
    auto found = fRegisteredFamilies.find(familyName);
    if (found != fRegisteredFamilies.end()) {
        return found->second;
    }
    return nullptr;
}

sk_sp<SkFontStyleSet> TypefaceFontProvider::onCreateStyleSet(int index) const {
    SkASSERT((unsigned)index < fRegisteredFamilies.size());
    auto found = fRegisteredFamilies.find(fFamilyNames[index]);
    if (found != fRegisteredFamilies.end()) {
        return found->second;
    }
    return nullptr;
}

sk_sp<SkTypeface> TypefaceFontProvider::onMatchFamilyStyle(const char familyName[],
                                                           const SkFontStyle& pattern) const {
    sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
    if (sset) {
        return sset->matchStyle(pattern);
    }
    return nullptr;
}

size_t TypefaceFontProvider::registerTypeface(sk_sp<SkTypeface> typeface) {
    if (typeface == nullptr) {
        return 0;
    }
    SkString familyName;
    typeface->getFamilyName(&familyName);
    return registerTypeface(std::move(typeface), std::move(familyName));
}

size_t TypefaceFontProvider::registerTypeface(sk_sp<SkTypeface> typeface,
                                              const SkString& familyName) {
    if (familyName.size() == 0) {
        return 0;
    }

    auto fname(familyName.c_str());
    auto found = fRegisteredFamilies.find(fname);
    if (found == fRegisteredFamilies.end()) {
        auto val = fRegisteredFamilies[fname] = sk_make_sp<TypefaceFontStyleSet>(familyName);
        fFamilyNames.emplace_back(fname);
        val->appendTypeface(std::move(typeface));
    } else {
        found->second->appendTypeface(std::move(typeface));
    }
    return 1;
}

sk_sp<SkTypeface> TypefaceFontProvider::onLegacyMakeTypeface(const char familyName[],
                                                             SkFontStyle style) const {
    if (familyName) {
        sk_sp<SkTypeface> matchedByFamily = this->matchFamilyStyle(familyName, style);
        if (matchedByFamily) {
            return matchedByFamily;
        }
    }
    if (this->countFamilies() == 0) {
        return nullptr;
    }
    sk_sp<SkFontStyleSet> defaultFamily = this->createStyleSet(0);
    if (!defaultFamily) {
        return nullptr;
    }
    return defaultFamily->matchStyle(style);
}

TypefaceFontStyleSet::TypefaceFontStyleSet(const SkString& familyName) : fFamilyName(familyName) {}

int TypefaceFontStyleSet::count() { return fStyles.size(); }

void TypefaceFontStyleSet::getStyle(int index, SkFontStyle* style, SkString* name) {
    SkASSERT(index < fStyles.size());
    if (style) {
        *style = fStyles[index]->fontStyle();
    }
    if (name) {
        *name = fFamilyName;
    }
}

sk_sp<SkTypeface> TypefaceFontStyleSet::createTypeface(int index) {
    SkASSERT(index < fStyles.size());
    return fStyles[index];
}

sk_sp<SkTypeface> TypefaceFontStyleSet::matchStyle(const SkFontStyle& pattern) {
    if (fStyles.empty()) {
        return nullptr;
    }
    std::vector<SkiaRsParaFontStyle> candidates;
    candidates.reserve(fStyles.size());
    for (const auto& tf : fStyles) {
        candidates.push_back(toRsFontStyle(tf->fontStyle()));
    }
    size_t bestIdx = 0;
    if (skia_rs_para_core_css3_match_best_index(
                toRsFontStyle(pattern), candidates.data(), candidates.size(), &bestIdx)) {
        return this->createTypeface(static_cast<int>(bestIdx));
    }
    return nullptr;
}

void TypefaceFontStyleSet::appendTypeface(sk_sp<SkTypeface> typeface) {
    if (typeface.get() != nullptr) {
        fStyles.emplace_back(std::move(typeface));
    }
}

// ============================================================================
// 6. FontCollection (`modules/skparagraph/src/FontCollection.cpp`)
// ============================================================================

struct FontCollection::FaceCache {
    mutable SkMutex fMutex;
    FaceCacheCore* fRust SK_GUARDED_BY(fMutex);

    FaceCache() : fRust(skia_rs_para_core_face_cache_new()) {}

    ~FaceCache() {
        reset();
        skia_rs_para_core_face_cache_free(fRust);
    }

    std::optional<std::vector<sk_sp<SkTypeface>>> find(
            const std::vector<SkString>& familyNames,
            SkFontStyle fontStyle,
            const std::optional<FontArguments>& fontArgs) {
        auto slices = makeFamilySlices(familyNames);
        auto argsView = extractOptFontArgsView(fontArgs);
        SkiaRsParaU64s out{};
        std::vector<sk_sp<SkTypeface>> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            if (!skia_rs_para_core_face_cache_find(
                        fRust, slices.data(), slices.size(), toRsFontStyle(fontStyle), &argsView, &out)) {
                return std::nullopt;
            }
            result.reserve(out.len);
            for (size_t i = 0; i < out.len; ++i) {
                result.emplace_back(sk_ref_sp(handleToTypeface(out.ptr[i])));
            }
        }
        skia_rs_para_core_free_u64s(out);
        return result;
    }

    std::vector<sk_sp<SkTypeface>> insertIfAbsent(
            const std::vector<SkString>& familyNames,
            SkFontStyle fontStyle,
            const std::optional<FontArguments>& fontArgs,
            const std::vector<sk_sp<SkTypeface>>& typefaces) {
        auto slices = makeFamilySlices(familyNames);
        auto argsView = extractOptFontArgsView(fontArgs);
        std::vector<uint64_t> handles;
        handles.reserve(typefaces.size());
        for (const auto& tf : typefaces) {
            handles.push_back(typefaceToHandle(tf));
        }
        SkiaRsParaU64s canonical{};
        std::vector<sk_sp<SkTypeface>> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            bool inserted = skia_rs_para_core_face_cache_insert_if_absent(
                    fRust,
                    slices.data(),
                    slices.size(),
                    toRsFontStyle(fontStyle),
                    &argsView,
                    handles.data(),
                    handles.size(),
                    &canonical);
            if (inserted) {
                for (const auto& tf : typefaces) {
                    SkSafeRef(tf.get());
                }
                result = typefaces;
            } else {
                result.reserve(canonical.len);
                for (size_t i = 0; i < canonical.len; ++i) {
                    result.emplace_back(sk_ref_sp(handleToTypeface(canonical.ptr[i])));
                }
            }
        }
        skia_rs_para_core_free_u64s(canonical);
        return result;
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_face_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) {
            SkSafeUnref(handleToTypeface(drained.ptr[i]));
        }
        skia_rs_para_core_free_u64s(drained);
    }
};

struct FontCollection::VariationCache {
    mutable SkMutex fMutex;
    VariationCacheCore* fRust SK_GUARDED_BY(fMutex);

    VariationCache() : fRust(skia_rs_para_core_variation_cache_new()) {}

    ~VariationCache() {
        reset();
        skia_rs_para_core_variation_cache_free(fRust);
    }

    std::optional<sk_sp<SkTypeface>> find(SkTypefaceID typefaceID, const FontArguments& args) {
        auto argsView = extractFontArgsView(args);
        uint64_t h = 0;
        SkAutoMutexExclusive lock(fMutex);
        if (!skia_rs_para_core_variation_cache_find(fRust, typefaceID, &argsView, &h)) {
            return std::nullopt;
        }
        return sk_ref_sp(handleToTypeface(h));
    }

    sk_sp<SkTypeface> insertIfAbsent(SkTypefaceID typefaceID,
                                     const FontArguments& args,
                                     sk_sp<SkTypeface> clone) {
        auto argsView = extractFontArgsView(args);
        uint64_t canonical = 0;
        SkAutoMutexExclusive lock(fMutex);
        bool inserted = skia_rs_para_core_variation_cache_insert_if_absent(
                fRust, typefaceID, &argsView, typefaceToHandle(clone), &canonical);
        if (inserted) {
            SkSafeRef(clone.get());
            return clone;
        }
        return sk_ref_sp(handleToTypeface(canonical));
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_variation_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) {
            SkSafeUnref(handleToTypeface(drained.ptr[i]));
        }
        skia_rs_para_core_free_u64s(drained);
    }
};

struct FontCollection::FallbackCache {
    SkMutex fMutex;
    FallbackCacheCore* fRust SK_GUARDED_BY(fMutex);

    FallbackCache() : fRust(skia_rs_para_core_fallback_cache_new()) {}

    ~FallbackCache() {
        reset();
        skia_rs_para_core_fallback_cache_free(fRust);
    }

    std::optional<sk_sp<SkTypeface>> find(SkUnichar unicode,
                                          bool emoji,
                                          const std::vector<SkString>& families,
                                          SkFontStyle style,
                                          const SkString& locale) {
        bool hasFamily = !families.empty();
        const uint8_t* famPtr =
                hasFamily ? reinterpret_cast<const uint8_t*>(families[0].c_str()) : nullptr;
        size_t famLen = hasFamily ? families[0].size() : 0;
        uint64_t h = 0;
        SkAutoMutexExclusive lock(fMutex);
        if (!skia_rs_para_core_fallback_cache_find(
                    fRust,
                    unicode,
                    emoji,
                    hasFamily,
                    famPtr,
                    famLen,
                    toRsFontStyle(style),
                    reinterpret_cast<const uint8_t*>(locale.c_str()),
                    locale.size(),
                    &h)) {
            return std::nullopt;
        }
        return sk_ref_sp(handleToTypeface(h));
    }

    sk_sp<SkTypeface> insert(SkUnichar unicode,
                             bool emoji,
                             const std::vector<SkString>& families,
                             SkFontStyle style,
                             const SkString& locale,
                             sk_sp<SkTypeface> typeface) {
        bool hasFamily = !families.empty();
        const uint8_t* famPtr =
                hasFamily ? reinterpret_cast<const uint8_t*>(families[0].c_str()) : nullptr;
        size_t famLen = hasFamily ? families[0].size() : 0;
        uint64_t canonical = 0;
        bool hasEvicted = false;
        uint64_t evictedHandle = 0;
        sk_sp<SkTypeface> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            bool inserted = skia_rs_para_core_fallback_cache_insert_if_absent(
                    fRust,
                    unicode,
                    emoji,
                    hasFamily,
                    famPtr,
                    famLen,
                    toRsFontStyle(style),
                    reinterpret_cast<const uint8_t*>(locale.c_str()),
                    locale.size(),
                    typefaceToHandle(typeface),
                    &canonical,
                    &hasEvicted,
                    &evictedHandle);
            if (inserted) {
                SkSafeRef(typeface.get());
                result = std::move(typeface);
            } else {
                result = sk_ref_sp(handleToTypeface(canonical));
            }
        }
        // Release evicted typeface outside fMutex.
        if (hasEvicted && evictedHandle != 0) {
            SkSafeUnref(handleToTypeface(evictedHandle));
        }
        return result;
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_fallback_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) {
            SkSafeUnref(handleToTypeface(drained.ptr[i]));
        }
        skia_rs_para_core_free_u64s(drained);
    }
};

FontCollection::FontCollection()
        : fFaceCache(std::make_unique<FaceCache>())
        , fVariationCache(std::make_unique<VariationCache>())
        , fFallbackCache(std::make_unique<FallbackCache>())
        , fEnableFontFallback(true)
        , fDefaultFamilyNames({SkString(DEFAULT_FONT_FAMILY)}) {}

FontCollection::~FontCollection() {}

size_t FontCollection::getFontManagersCount() const { return this->getFontManagerOrder().size(); }

void FontCollection::resetResolutionCaches() {
    fParagraphCache.reset();
    fFaceCache->reset();
    fFallbackCache->reset();
}

void FontCollection::setAssetFontManager(sk_sp<SkFontMgr> font_manager) {
    if (fAssetFontManager != font_manager) {
        fAssetFontManager = std::move(font_manager);
        this->resetResolutionCaches();
    }
}

void FontCollection::setDynamicFontManager(sk_sp<SkFontMgr> font_manager) {
    if (fDynamicFontManager != font_manager) {
        fDynamicFontManager = std::move(font_manager);
        this->resetResolutionCaches();
    }
}

void FontCollection::setTestFontManager(sk_sp<SkFontMgr> font_manager) {
    if (fTestFontManager != font_manager) {
        fTestFontManager = std::move(font_manager);
        this->resetResolutionCaches();
    }
}

void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fontManager,
                                           const char defaultFamilyName[]) {
    fDefaultFontManager = std::move(fontManager);
    fDefaultFamilyNames.emplace_back(defaultFamilyName);
    this->resetResolutionCaches();
}

void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fontManager,
                                           const std::vector<SkString>& defaultFamilyNames) {
    if (fDefaultFontManager != fontManager || fDefaultFamilyNames != defaultFamilyNames) {
        fDefaultFontManager = std::move(fontManager);
        fDefaultFamilyNames = defaultFamilyNames;
        this->resetResolutionCaches();
    }
}

void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fontManager) {
    if (fDefaultFontManager != fontManager) {
        fDefaultFontManager = std::move(fontManager);
        this->resetResolutionCaches();
    }
}

std::vector<sk_sp<SkFontMgr>> FontCollection::getFontManagerOrder() const {
    uint8_t slots[4] = {};
    size_t count = skia_rs_para_core_font_manager_order(
            fDynamicFontManager != nullptr,
            fAssetFontManager != nullptr,
            fTestFontManager != nullptr,
            fDefaultFontManager != nullptr,
            fEnableFontFallback,
            slots);
    std::vector<sk_sp<SkFontMgr>> order;
    order.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        switch (slots[i]) {
            case 0:
                order.push_back(fDynamicFontManager);
                break;
            case 1:
                order.push_back(fAssetFontManager);
                break;
            case 2:
                order.push_back(fTestFontManager);
                break;
            case 3:
                order.push_back(fDefaultFontManager);
                break;
            default:
                break;
        }
    }
    return order;
}

std::vector<sk_sp<SkTypeface>> FontCollection::findTypefaces(
        const std::vector<SkString>& familyNames, SkFontStyle fontStyle) {
    return findTypefaces(familyNames, fontStyle, std::nullopt);
}

std::vector<sk_sp<SkTypeface>> FontCollection::findTypefaces(
        const std::vector<SkString>& familyNames,
        SkFontStyle fontStyle,
        const std::optional<FontArguments>& fontArgs) {
    if (auto cached = fFaceCache->find(familyNames, fontStyle, fontArgs)) {
        return std::move(*cached);
    }

    std::vector<sk_sp<SkTypeface>> typefaces;
    for (const SkString& familyName : familyNames) {
        sk_sp<SkTypeface> match = matchTypeface(familyName, fontStyle);
        if (match && fontArgs) {
            match = cloneTypeface(match, fontArgs.value());
        }
        if (match) {
            typefaces.emplace_back(std::move(match));
        }
    }

    if (typefaces.empty()) {
        sk_sp<SkTypeface> match;
        for (const SkString& familyName : fDefaultFamilyNames) {
            match = matchTypeface(familyName, fontStyle);
            if (match) {
                break;
            }
        }
        if (!match) {
            for (const auto& manager : this->getFontManagerOrder()) {
                match = manager->legacyMakeTypeface(nullptr, fontStyle);
                if (match) {
                    break;
                }
            }
        }
        if (match) {
            if (fontArgs) {
                match = cloneTypeface(match, fontArgs.value());
            }
            typefaces.emplace_back(std::move(match));
        }
    }

    return fFaceCache->insertIfAbsent(familyNames, fontStyle, fontArgs, typefaces);
}

sk_sp<SkTypeface> FontCollection::matchTypeface(const SkString& familyName, SkFontStyle fontStyle) {
    for (const auto& manager : this->getFontManagerOrder()) {
        sk_sp<SkTypeface> match(manager->matchFamilyStyle(familyName.c_str(), fontStyle));
        if (match) {
            return match;
        }

        sk_sp<SkFontStyleSet> set(manager->matchFamily(familyName.c_str()));
        if (!set || set->count() == 0) {
            continue;
        }

        match = set->matchStyle(fontStyle);
        if (match) {
            return match;
        }
    }
    return nullptr;
}

sk_sp<SkTypeface> FontCollection::defaultFallback(SkUnichar unicode,
                                                  const std::vector<SkString>& families,
                                                  SkFontStyle fontStyle,
                                                  const SkString& locale,
                                                  const std::optional<FontArguments>& fontArgs) {
    sk_sp<SkTypeface> typeface;
    if (auto cached = fFallbackCache->find(unicode, false, families, fontStyle, locale)) {
        typeface = std::move(*cached);
    } else {
        for (const auto& manager : this->getFontManagerOrder()) {
            std::vector<const char*> bcp47;
            if (!locale.isEmpty()) {
                bcp47.push_back(locale.c_str());
            }
            const char* familyName = families.empty() ? nullptr : families[0].c_str();
            typeface = manager->matchFamilyStyleCharacter(
                    familyName, fontStyle, bcp47.data(), bcp47.size(), unicode);
            if (typeface != nullptr) {
                break;
            }
        }
        typeface = fFallbackCache->insert(
                unicode, false, families, fontStyle, locale, std::move(typeface));
    }

    if (typeface && fontArgs) {
        typeface = cloneTypeface(typeface, fontArgs.value());
    }
    return typeface;
}

sk_sp<SkTypeface> FontCollection::defaultEmojiFallback(SkUnichar emojiStart,
                                                       SkFontStyle fontStyle,
                                                       const SkString& locale) {
#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
    const std::vector<SkString> emptyFamilies;
    const SkString emptyLocale;
    sk_sp<SkTypeface> emojiTypeface;
    if (auto cached =
                fFallbackCache->find(-1, true, emptyFamilies, SkFontStyle(), emptyLocale)) {
        emojiTypeface = std::move(*cached);
    } else {
        for (const auto& manager : this->getFontManagerOrder()) {
            if ((emojiTypeface = manager->matchFamilyStyle(kColorEmojiFontMac, SkFontStyle()))) {
                break;
            }
        }
        emojiTypeface = fFallbackCache->insert(
                -1, true, emptyFamilies, SkFontStyle(), emptyLocale, std::move(emojiTypeface));
    }
    if (emojiTypeface != nullptr) {
        return emojiTypeface;
    }
#endif

    const std::vector<SkString> noFamilies;
    if (auto cached = fFallbackCache->find(emojiStart, true, noFamilies, fontStyle, locale)) {
        return std::move(*cached);
    }

    sk_sp<SkTypeface> typeface;
    for (const auto& manager : this->getFontManagerOrder()) {
        std::vector<const char*> bcp47;
#if !defined(SK_BUILD_FOR_MAC) && !defined(SK_BUILD_FOR_IOS)
        bcp47.push_back(kColorEmojiLocale);
#endif
        if (!locale.isEmpty()) {
            bcp47.push_back(locale.c_str());
        }
        typeface = manager->matchFamilyStyleCharacter(
                nullptr, fontStyle, bcp47.data(), bcp47.size(), emojiStart);
        if (typeface != nullptr) {
            break;
        }
    }
    return fFallbackCache->insert(
            emojiStart, true, noFamilies, fontStyle, locale, std::move(typeface));
}

sk_sp<SkTypeface> FontCollection::defaultFallback() {
    if (fDefaultFontManager == nullptr) {
        return nullptr;
    }
    for (const SkString& familyName : fDefaultFamilyNames) {
        sk_sp<SkTypeface> match =
                fDefaultFontManager->matchFamilyStyle(familyName.c_str(), SkFontStyle());
        if (match) {
            return match;
        }
    }
    return nullptr;
}

sk_sp<SkTypeface> FontCollection::cloneTypeface(const sk_sp<SkTypeface>& typeface,
                                                const FontArguments& args) {
    if (auto cached = fVariationCache->find(typeface->uniqueID(), args)) {
        return std::move(*cached);
    }
    sk_sp<SkTypeface> clone = args.CloneTypeface(typeface);
    return fVariationCache->insertIfAbsent(typeface->uniqueID(), args, std::move(clone));
}

void FontCollection::disableFontFallback() {
    if (fEnableFontFallback) {
        fEnableFontFallback = false;
        this->resetResolutionCaches();
    }
}

void FontCollection::enableFontFallback() {
    if (!fEnableFontFallback) {
        fEnableFontFallback = true;
        this->resetResolutionCaches();
    }
}

void FontCollection::clearCaches() {
    fParagraphCache.reset();
    fFaceCache->reset();
    fVariationCache->reset();
    fFallbackCache->reset();
    SkShapers::HB::PurgeCaches();
}

// ============================================================================
// 7. ParagraphCache (`modules/skparagraph/src/ParagraphCache.cpp`)
// ============================================================================

class ParagraphCacheValue {
public:
    explicit ParagraphCacheValue(const ParagraphImpl* paragraph)
            : fRuns(paragraph->fRuns)
            , fUnresolvedGlyphs(paragraph->fUnresolvedGlyphs)
            , fUnresolvedCodepoints(paragraph->fUnresolvedCodepoints)
            , fClusters(paragraph->fClusters)
            , fClustersIndexFromCodeUnit(paragraph->fClustersIndexFromCodeUnit)
            , fCodeUnitProperties(paragraph->fCodeUnitProperties)
            , fWords(paragraph->fWords)
            , fBidiRegions(paragraph->fBidiRegions)
            , fHasLineBreaks(paragraph->fHasLineBreaks)
            , fHasWhitespacesInside(paragraph->fHasWhitespacesInside)
            , fHasDefaultIgnorables(paragraph->fHasDefaultIgnorables)
            , fTrailingSpaces(paragraph->fTrailingSpaces)
            , fFontSwitches(paragraph->fFontSwitches) {}

    TArray<Run> fRuns;
    size_t fUnresolvedGlyphs;
    std::shared_ptr<std::unordered_set<SkUnichar>> fUnresolvedCodepoints;
    TArray<Cluster, true> fClusters;
    TArray<size_t, true> fClustersIndexFromCodeUnit;
    TArray<SkUnicode::CodeUnitFlags, true> fCodeUnitProperties;
    std::vector<size_t> fWords;
    std::vector<SkUnicode::BidiRegion> fBidiRegions;
    bool fHasLineBreaks;
    bool fHasWhitespacesInside;
    bool fHasDefaultIgnorables;
    TextIndex fTrailingSpaces;
    TArray<ResolvedFontDescriptor> fFontSwitches;
};

struct ParagraphCache::Entry {
    explicit Entry(ParagraphCacheValue* value) : fValue(value) {}
    std::unique_ptr<ParagraphCacheValue> fValue;
};

struct ParagraphCache::Cache {
    ParagraphCacheCore* fRust;

    Cache() : fRust(skia_rs_para_core_cache_new()) {}

    ~Cache() {
        SkiaRsParaU64s drained{};
        skia_rs_para_core_cache_reset(fRust, &drained);
        for (size_t i = 0; i < drained.len; ++i) {
            delete reinterpret_cast<Entry*>(static_cast<uintptr_t>(drained.ptr[i]));
        }
        skia_rs_para_core_free_u64s(drained);
        skia_rs_para_core_cache_free(fRust);
    }

    void printStatistics() const {
        SkiaRsParaCacheStats stats = skia_rs_para_core_cache_stats(fRust);
        SkDebugf("--- Paragraph Cache ---\n");
        SkDebugf("Total requests: %d\n", stats.total_requests);
        SkDebugf("Cache misses: %d\n", stats.cache_misses);
        SkDebugf("Cache miss %%: %f\n",
                 (stats.total_requests > 0) ? 100.f * stats.cache_misses / stats.total_requests
                                            : 0.f);
        int cacheHits = stats.total_requests - stats.cache_misses;
        SkDebugf("Hash miss %%: %f\n",
                 (cacheHits > 0) ? 100.f * stats.hash_misses / cacheHits : 0.f);
        SkDebugf("---------------------\n");
    }
};

namespace {

struct CacheKeyBuilder {
    std::vector<TextStyleViewStorage> placeholderStyleStorage;
    std::vector<SkiaRsParaCachePlaceholderView> placeholders;
    std::vector<TextStyleViewStorage> blockStyleStorage;
    std::vector<SkiaRsParaCacheBlockView> blocks;
    std::vector<SkiaRsParaSlice> strutFamilies;
    SkiaRsParaCacheKeyView view{};

    void build(const ParagraphImpl* paragraph,
               const SkString& text,
               const TArray<Placeholder>& phs,
               const TArray<Block>& textStyles,
               const ParagraphStyle& paraStyle) {
        (void)paragraph;
        placeholderStyleStorage.resize(phs.size());
        placeholders.reserve(phs.size());
        for (int i = 0; i < phs.size(); ++i) {
            const auto& ph = phs[i];
            placeholderStyleStorage[i].populateFromPublic(
                    ph.fTextStyle, ph.fTextStyle.getHeight(), true, nullptr, nullptr);
            placeholders.push_back(SkiaRsParaCachePlaceholderView{
                    ph.fRange.start,
                    ph.fRange.end,
                    toRsPlaceholderStyle(ph.fStyle),
                    placeholderStyleStorage[i].view,
            });
        }

        blockStyleStorage.resize(textStyles.size());
        blocks.reserve(textStyles.size());
        for (int i = 0; i < textStyles.size(); ++i) {
            const auto& blk = textStyles[i];
            blockStyleStorage[i].populateFromPublic(
                    blk.fStyle, blk.fStyle.getHeight(), true, nullptr, nullptr);
            blocks.push_back(SkiaRsParaCacheBlockView{
                    blk.fRange.start,
                    blk.fRange.end,
                    blockStyleStorage[i].view,
            });
        }

        const StrutStyle& strut = paraStyle.getStrutStyle();
        strutFamilies = makeFamilySlices(strut.getFontFamilies());
        SkiaRsParaStrutStyleView strutView{
                strutFamilies.data(),
                strutFamilies.size(),
                toRsFontStyle(strut.getFontStyle()),
                strut.getFontSize(),
                strut.getHeight(),
                strut.getLeading(),
                strut.getForceStrutHeight(),
                strut.getStrutEnabled(),
                strut.getHeightOverride(),
                strut.getHalfLeading(),
        };

        view.text_ptr = reinterpret_cast<const uint8_t*>(text.c_str());
        view.text_len = text.size();
        view.placeholders_ptr = placeholders.data();
        view.placeholders_len = placeholders.size();
        view.blocks_ptr = blocks.data();
        view.blocks_len = blocks.size();
        view.text_direction = static_cast<uint8_t>(paraStyle.getTextDirection());
        view.replace_tab_characters = paraStyle.getReplaceTabCharacters();
        view.fake_missing_font_styles = paraStyle.fakeMissingFontStyles();
        view.letter_spacing_by_css_spec = paraStyle.getLetterSpacingByCSSSpec();
        view.strut_style = strutView;
    }
};

}  // namespace

ParagraphCache::ParagraphCache()
        : fChecker([](ParagraphImpl*, const char*, bool) {})
        , fCache(std::make_unique<Cache>()) {}

ParagraphCache::~ParagraphCache() {}

void ParagraphCache::turnOn(bool value) { skia_rs_para_core_cache_turn_on(fCache->fRust, value); }

int ParagraphCache::count() { return skia_rs_para_core_cache_count(fCache->fRust); }

void ParagraphCache::updateTo(ParagraphImpl* paragraph, const Entry* entry) {
    paragraph->fRuns.clear();
    paragraph->fRuns = entry->fValue->fRuns;
    paragraph->fUnresolvedGlyphs = entry->fValue->fUnresolvedGlyphs;
    paragraph->fUnresolvedCodepoints = entry->fValue->fUnresolvedCodepoints;
    paragraph->fClusters = entry->fValue->fClusters;
    paragraph->fClustersIndexFromCodeUnit = entry->fValue->fClustersIndexFromCodeUnit;
    paragraph->fCodeUnitProperties = entry->fValue->fCodeUnitProperties;
    paragraph->fWords = entry->fValue->fWords;
    paragraph->fBidiRegions = entry->fValue->fBidiRegions;
    paragraph->fHasLineBreaks = entry->fValue->fHasLineBreaks;
    paragraph->fHasWhitespacesInside = entry->fValue->fHasWhitespacesInside;
    paragraph->fHasDefaultIgnorables = entry->fValue->fHasDefaultIgnorables;
    paragraph->fTrailingSpaces = entry->fValue->fTrailingSpaces;
    paragraph->fFontSwitches = entry->fValue->fFontSwitches;
    for (auto& run : paragraph->fRuns) {
        run.setOwner(paragraph);
    }
}

void ParagraphCache::printStatistics() { fCache->printStatistics(); }

void ParagraphCache::abandon() { this->reset(); }

void ParagraphCache::reset() {
    SkiaRsParaU64s drained{};
    {
        SkAutoMutexExclusive lock(fParagraphMutex);
        skia_rs_para_core_cache_reset(fCache->fRust, &drained);
    }
    for (size_t i = 0; i < drained.len; ++i) {
        delete reinterpret_cast<Entry*>(static_cast<uintptr_t>(drained.ptr[i]));
    }
    skia_rs_para_core_free_u64s(drained);
}

bool ParagraphCache::findParagraph(ParagraphImpl* paragraph) {
    SkAutoMutexExclusive lock(fParagraphMutex);
    if (!skia_rs_para_core_cache_is_on(fCache->fRust)) {
        return false;
    }
    CacheKeyBuilder keyBuilder;
    keyBuilder.build(paragraph,
                     paragraph->fText,
                     paragraph->fPlaceholders,
                     paragraph->fTextStyles,
                     paragraph->paragraphStyle());
    uint64_t handle = 0;
    if (!skia_rs_para_core_cache_find(fCache->fRust, &keyBuilder.view, &handle)) {
        fChecker(paragraph, "missingParagraph", true);
        return false;
    }
    const Entry* entry = reinterpret_cast<const Entry*>(static_cast<uintptr_t>(handle));
    updateTo(paragraph, entry);
    fChecker(paragraph, "foundParagraph", true);
    return true;
}

bool ParagraphCache::updateParagraph(ParagraphImpl* paragraph) {
    Entry* evictedEntry = nullptr;
    bool inserted = false;
    {
        SkAutoMutexExclusive lock(fParagraphMutex);
        if (!skia_rs_para_core_cache_is_on(fCache->fRust)) {
            return false;
        }
        CacheKeyBuilder keyBuilder;
        keyBuilder.build(paragraph,
                         paragraph->fText,
                         paragraph->fPlaceholders,
                         paragraph->fTextStyles,
                         paragraph->paragraphStyle());
        uint8_t decision = skia_rs_para_core_cache_prepare_update(fCache->fRust, &keyBuilder.view);
        if (decision == 3) {  // ShouldInsert
            ParagraphCacheValue* value = new ParagraphCacheValue(paragraph);
            Entry* entry = new Entry(value);
            bool hasEvicted = false;
            uint64_t evictedHandle = 0;
            skia_rs_para_core_cache_insert(
                    fCache->fRust,
                    &keyBuilder.view,
                    static_cast<uint64_t>(reinterpret_cast<uintptr_t>(entry)),
                    &hasEvicted,
                    &evictedHandle);
            if (hasEvicted && evictedHandle != 0) {
                evictedEntry = reinterpret_cast<Entry*>(static_cast<uintptr_t>(evictedHandle));
            }
            fChecker(paragraph, "addedParagraph", true);
            inserted = true;
        }
    }
    delete evictedEntry;
    return inserted;
}

bool ParagraphCache::isPossiblyTextEditing(ParagraphImpl* paragraph) {
    return skia_rs_para_core_cache_is_possibly_text_editing(
            fCache->fRust,
            reinterpret_cast<const uint8_t*>(paragraph->fText.c_str()),
            paragraph->fText.size());
}

// ============================================================================
// 8. OneLineShaper (`modules/skparagraph/src/OneLineShaper.cpp`)
// ============================================================================

namespace {

inline SkiaRsParaRunShapingView makeRunShapingView(const Run& run,
                                                   TextIndex currentTextStart,
                                                   const TArray<SkUnicode::CodeUnitFlags, true>& props) {
    auto glyphs = run.glyphs();
    auto clusters = run.clusterIndexes();
    return SkiaRsParaRunShapingView{
            currentTextStart,
            run.textRange().start,
            run.textRange().end,
            run.leftToRight(),
            glyphs.data(),
            glyphs.size(),
            clusters.data(),
            clusters.size(),
            reinterpret_cast<const uint32_t*>(props.data()),
            static_cast<size_t>(props.size()),
    };
}

}  // namespace

void OneLineShaper::commitRunBuffer(const RunInfo&) {
    fCurrentRun->commit(fShapingBuffer);

    auto oldUnresolvedCount = fUnresolvedBlocks.size();

    sortOutGlyphs([&](GlyphRange block) {
        if (block.width() == 0) {
            return;
        }
        addUnresolvedWithRun(block);
    });

    bool hasLast = !fUnresolvedBlocks.empty();
    SkiaRsParaRange lastText = hasLast
                                       ? SkiaRsParaRange{fUnresolvedBlocks.back().fText.start,
                                                         fUnresolvedBlocks.back().fText.end}
                                       : SkiaRsParaRange{0, 0};
    uint8_t decision = skia_rs_para_core_ols_commit_decision(
            oldUnresolvedCount,
            fUnresolvedBlocks.size(),
            SkiaRsParaRange{fCurrentRun->textRange().start, fCurrentRun->textRange().end},
            hasLast,
            lastText);

    if (decision == 0) {  // AddFullyResolved
        addFullyResolved();
        return;
    } else if (decision == 1) {  // PreserveFrontRun
        auto& unresolved = fUnresolvedBlocks.back();
        auto& front = fUnresolvedBlocks.front();
        if (front.fRun != nullptr) {
            unresolved.fRun = front.fRun;
            unresolved.fGlyphs = front.fGlyphs;
        }
        return;
    }

    fillGaps(oldUnresolvedCount);
}

#ifdef SK_DEBUG
void OneLineShaper::printState() {
    SkDebugf("Resolved: %zu\n", fResolvedBlocks.size());
    for (auto& resolved : fResolvedBlocks) {
        if (resolved.fRun == nullptr) {
            SkDebugf("[%zu:%zu) unresolved\n", resolved.fText.start, resolved.fText.end);
            continue;
        }
        SkString name("???");
        if (resolved.fRun->fFont.getTypeface() != nullptr) {
            resolved.fRun->fFont.getTypeface()->getFamilyName(&name);
        }
        SkDebugf("[%zu:%zu) ", resolved.fGlyphs.start, resolved.fGlyphs.end);
        SkDebugf("[%zu:%zu) with %s\n", resolved.fText.start, resolved.fText.end, name.c_str());
    }
    auto size = fUnresolvedBlocks.size();
    SkDebugf("Unresolved: %zu\n", size);
    for (const auto& unresolved : fUnresolvedBlocks) {
        SkDebugf("[%zu:%zu)\n", unresolved.fText.start, unresolved.fText.end);
    }
}
#endif

void OneLineShaper::fillGaps(size_t startingCount) {
    std::vector<SkiaRsParaUnresolvedPair> pairs;
    pairs.reserve(fUnresolvedBlocks.size() - startingCount);
    for (size_t i = startingCount; i < fUnresolvedBlocks.size(); ++i) {
        const auto& u = fUnresolvedBlocks[i];
        pairs.push_back(SkiaRsParaUnresolvedPair{
                SkiaRsParaRange{u.fText.start, u.fText.end},
                SkiaRsParaRange{u.fGlyphs.start, u.fGlyphs.end},
        });
    }

    SkiaRsParaFillGapsOut out{};
    skia_rs_para_core_ols_fill_gaps(
            SkiaRsParaRange{fCurrentRun->fTextRange.start, fCurrentRun->fTextRange.end},
            fCurrentRun->size(),
            fCurrentRun->leftToRight(),
            pairs.data(),
            pairs.size(),
            &out);

    for (size_t i = 0; i < out.updated_texts_len; ++i) {
        fUnresolvedBlocks[startingCount + i].fText =
                TextRange(out.updated_texts_ptr[i].start, out.updated_texts_ptr[i].end);
    }
    for (size_t i = 0; i < out.resolved_len; ++i) {
        const auto& piece = out.resolved_ptr[i];
        TextRange tr(piece.text.start, piece.text.end);
        GlyphRange gr(piece.glyphs.start, piece.glyphs.end);
        fResolvedBlocks.emplace_back(fCurrentRun, tr, gr, gr.width());
    }
    skia_rs_para_core_ols_free_fill_gaps(out);
}

void OneLineShaper::finish(const Block& block, SkScalar height, SkScalar& advanceX) {
    auto blockText = block.fRange;

    std::vector<SkiaRsParaFinishBlockIn> resIn;
    resIn.reserve(fResolvedBlocks.size());
    for (size_t i = 0; i < fResolvedBlocks.size(); ++i) {
        const auto& b = fResolvedBlocks[i];
        resIn.push_back(SkiaRsParaFinishBlockIn{
                b.fRun != nullptr,
                b.fRun != nullptr ? b.fRun->size() : 0,
                SkiaRsParaRange{b.fText.start, b.fText.end},
                SkiaRsParaRange{b.fGlyphs.start, b.fGlyphs.end},
                i,
                false,
        });
    }

    std::vector<RunBlock> drainedUnresolved;
    drainedUnresolved.reserve(fUnresolvedBlocks.size());
    std::vector<SkiaRsParaFinishBlockIn> unresIn;
    unresIn.reserve(fUnresolvedBlocks.size());
    while (!fUnresolvedBlocks.empty()) {
        drainedUnresolved.push_back(std::move(fUnresolvedBlocks.front()));
        fUnresolvedBlocks.pop_front();
        const auto& b = drainedUnresolved.back();
        unresIn.push_back(SkiaRsParaFinishBlockIn{
                b.fRun != nullptr,
                b.fRun != nullptr ? b.fRun->size() : 0,
                SkiaRsParaRange{b.fText.start, b.fText.end},
                SkiaRsParaRange{b.fGlyphs.start, b.fGlyphs.end},
                drainedUnresolved.size() - 1,
                true,
        });
    }

    SkiaRsParaFinishPlanOut plan{};
    skia_rs_para_core_ols_plan_finish(blockText.start,
                                      resIn.data(),
                                      resIn.size(),
                                      unresIn.data(),
                                      unresIn.size(),
                                      &plan);

    fUnresolvedGlyphs += plan.added_unresolved_glyphs;
    for (size_t i = 0; i < plan.unresolved_ranges.len; ++i) {
        const auto& r = plan.unresolved_ranges.ptr[i];
        fParagraph->addUnresolvedCodepoints(TextRange(r.start, r.end));
    }

    if (fParagraph->fRuns.empty()) {
        fParagraph->fRuns.reserve_exact(SkToInt(plan.items_len));
    }

    size_t lastTextEnd = blockText.start;
    for (size_t idx = 0; idx < plan.items_len; ++idx) {
        const auto& item = plan.items_ptr[idx];
        RunBlock& resolvedBlock = item.from_unresolved ? drainedUnresolved[item.source_index]
                                                       : fResolvedBlocks[item.source_index];

        if (resolvedBlock.fRun != nullptr) {
            fParagraph->fFontSwitches.emplace_back(item.text.start, resolvedBlock.fRun->fFont);
        }

        auto run = resolvedBlock.fRun;
        GlyphRange glyphs(item.glyphs.start, item.glyphs.end);
        TextRange text(item.text.start, item.text.end);
        if (lastTextEnd != text.start) {
            SkDEBUGF("Text ranges mismatch: ...:%zu] - [%zu:%zu] (%zu-%zu)\n",
                     lastTextEnd,
                     text.start,
                     text.end,
                     glyphs.start,
                     glyphs.end);
            SkASSERT(false);
        }
        lastTextEnd = text.end;

        if (item.is_fully_resolved) {
            resolvedBlock.fRun->fIndex = this->fParagraph->fRuns.size();
            this->fParagraph->fRuns.emplace_back(*resolvedBlock.fRun);
            resolvedBlock.fRun.reset();
            continue;
        } else if (run == nullptr) {
            continue;
        }

        auto runAdvance =
                SkVector::Make(run->posX(glyphs.end) - run->posX(glyphs.start), run->fAdvance.fY);
        const SkShaper::RunHandler::RunInfo info = {
                run->fFont,
                run->fBidiLevel,
                run->fScript,
                run->fLanguage.c_str(),
                runAdvance,
                glyphs.width(),
                SkShaper::RunHandler::Range(text.start - run->fClusterStart, text.width()),
        };
        this->fParagraph->fRuns.emplace_back(this->fParagraph,
                                             info,
                                             run->fClusterStart,
                                             height,
                                             block.fStyle.getHalfLeading(),
                                             block.fStyle.getBaselineShift(),
                                             this->fParagraph->fRuns.size(),
                                             advanceX);
        auto piece = &this->fParagraph->fRuns.back();
        SkSpan<const SkPoint> offsets = run->offsets();
        bool hasOffsets = false;
        for (size_t i = glyphs.start; i < glyphs.end && !offsets.empty(); ++i) {
            hasOffsets |= offsets[i] != SkPoint{0, 0};
        }
        piece->allocateGlyphData(glyphs.width(), hasOffsets);
        Run::GlyphData* pieceData = piece->fGlyphData.get();

        SkPoint zero = {run->posX(glyphs.start), 0};
        for (size_t i = glyphs.start; i <= glyphs.end; ++i) {
            auto index = i - glyphs.start;
            if (i < glyphs.end) {
                pieceData->glyphs()[index] = run->glyphs()[i];
                pieceData->clusterIndexes()[index] = run->clusterIndex(i);
                if (hasOffsets) {
                    pieceData->offsets()[index] = offsets[i];
                }
            }
            pieceData->positions()[index] = run->positions()[i] - zero;
            pieceData->positions()[index].fX += advanceX;
        }

        fAdvance.fX += runAdvance.fX;
        fAdvance.fY = std::max(fAdvance.fY, runAdvance.fY);
    }

    skia_rs_para_core_ols_free_finish_plan(plan);

    advanceX = fAdvance.fX;
    if (lastTextEnd != blockText.end) {
        SkDEBUGF("Last range mismatch: %zu - %zu\n", lastTextEnd, blockText.end);
        SkASSERT(false);
    }
    fResolvedBlocks.clear();
}

TextRange OneLineShaper::normalizeTextRange(GlyphRange glyphRange) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    SkiaRsParaRange r = skia_rs_para_core_ols_normalize_text_range(
            &view, SkiaRsParaRange{glyphRange.start, glyphRange.end});
    return TextRange(r.start, r.end);
}

void OneLineShaper::addFullyResolved() {
    if (this->fCurrentRun->fTextRange.empty()) {
        return;
    }
    RunBlock resolved(fCurrentRun,
                      this->fCurrentRun->fTextRange,
                      GlyphRange(0, this->fCurrentRun->size()),
                      this->fCurrentRun->size());
    fResolvedBlocks.emplace_back(resolved);
}

void OneLineShaper::addUnresolvedWithRun(GlyphRange glyphRange) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    bool lastSameRun = !fUnresolvedBlocks.empty() && fUnresolvedBlocks.back().fRun != nullptr &&
                       fUnresolvedBlocks.back().fRun->fIndex == fCurrentRun->fIndex;
    SkiaRsParaRange lastText = lastSameRun ? SkiaRsParaRange{fUnresolvedBlocks.back().fText.start,
                                                             fUnresolvedBlocks.back().fText.end}
                                           : SkiaRsParaRange{EMPTY_INDEX, EMPTY_INDEX};
    SkiaRsParaRange lastGlyphs =
            lastSameRun ? SkiaRsParaRange{fUnresolvedBlocks.back().fGlyphs.start,
                                          fUnresolvedBlocks.back().fGlyphs.end}
                        : SkiaRsParaRange{EMPTY_INDEX, EMPTY_INDEX};

    SkiaRsParaRange outText{};
    SkiaRsParaRange outGlyphs{};
    uint8_t action = skia_rs_para_core_ols_merge_or_append_unresolved(
            &view,
            SkiaRsParaRange{glyphRange.start, glyphRange.end},
            fCurrentRun->fIndex,
            lastSameRun,
            lastText,
            lastGlyphs,
            &outText,
            &outGlyphs);

    switch (action) {
        case 0: {  // PushNew
            RunBlock unresolved(fCurrentRun,
                                TextRange(outText.start, outText.end),
                                GlyphRange(outGlyphs.start, outGlyphs.end),
                                0);
            if (unresolved.fGlyphs.width() == fCurrentRun->size()) {
                SkASSERT(unresolved.fText.width() == fCurrentRun->fTextRange.width());
            }
            fUnresolvedBlocks.emplace_back(std::move(unresolved));
            break;
        }
        case 1: {  // ExtendLastEnd
            fUnresolvedBlocks.back().fText.end = outText.end;
            fUnresolvedBlocks.back().fGlyphs.end = outGlyphs.end;
            break;
        }
        case 2:  // Ignore
            break;
        case 3: {  // UnionLast
            fUnresolvedBlocks.back().fText = TextRange(outText.start, outText.end);
            fUnresolvedBlocks.back().fGlyphs = GlyphRange(outGlyphs.start, outGlyphs.end);
            break;
        }
        default:
            break;
    }
}

void OneLineShaper::sortOutGlyphs(std::function<void(GlyphRange)>&& sortOutUnresolvedBLock) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    SkiaRsParaRanges out{};
    skia_rs_para_core_ols_sort_out_glyphs(&view, &out);
    for (size_t i = 0; i < out.len; ++i) {
        sortOutUnresolvedBLock(GlyphRange(out.ptr[i].start, out.ptr[i].end));
    }
    skia_rs_para_core_free_ranges(out);
}

void OneLineShaper::iterateThroughFontStyles(TextRange textRange,
                                             SkSpan<Block> styleSpan,
                                             const ShapeSingleFontVisitor& visitor) {
    Block combinedBlock;
    TArray<SkShaper::Feature> features;

    auto addFeatures = [&features](const Block& block) {
        auto ffList = block.fStyle.getFontFeatures();
        std::vector<SkiaRsParaFontFeatureView> fViews;
        fViews.reserve(ffList.size());
        for (const auto& ff : ffList) {
            if (ff.fName.size() != 4) {
                SkDEBUGF("Incorrect font feature: %s=%d\n", ff.fName.c_str(), ff.fValue);
            }
            fViews.push_back(SkiaRsParaFontFeatureView{
                    reinterpret_cast<const uint8_t*>(ff.fName.c_str()),
                    ff.fName.size(),
                    ff.fValue,
            });
        }
        SkiaRsParaShaperFeatures built{};
        skia_rs_para_core_ols_build_block_features(
                SkiaRsParaRange{block.fRange.start, block.fRange.end},
                fViews.data(),
                fViews.size(),
                block.fStyle.getLetterSpacing(),
                &built);
        for (size_t i = 0; i < built.len; ++i) {
            features.emplace_back(SkShaper::Feature{
                    built.ptr[i].tag, built.ptr[i].value, built.ptr[i].start, built.ptr[i].end});
        }
        skia_rs_para_core_ols_free_features(built);
    };

    for (auto& block : styleSpan) {
        BlockRange blockRange(std::max(block.fRange.start, textRange.start),
                              std::min(block.fRange.end, textRange.end));
        if (blockRange.empty()) {
            continue;
        }
        SkASSERT(combinedBlock.fRange.width() == 0 || combinedBlock.fRange.end == block.fRange.start);

        if (!combinedBlock.fRange.empty()) {
            if (block.fStyle.matchOneAttribute(StyleType::kFont, combinedBlock.fStyle)) {
                combinedBlock.add(blockRange);
                addFeatures(block);
                continue;
            }
            visitor(combinedBlock, features);
        }

        combinedBlock.fRange = blockRange;
        combinedBlock.fStyle = block.fStyle;
        features.clear();
        addFeatures(block);
    }

    visitor(combinedBlock, features);
}

void OneLineShaper::matchResolvedFonts(const TextStyle& textStyle,
                                       const TypefaceVisitor& visitor) {
    std::vector<sk_sp<SkTypeface>> typefaces = fParagraph->fFontCollection->findTypefaces(
            textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getFontArguments());

    for (const auto& typeface : typefaces) {
        if (visitor(typeface) == Resolved::Everything) {
            return;
        }
    }

    if (fParagraph->fFontCollection->fontFallbackEnabled()) {
        std::vector<RunBlock> hopelessBlocks;
        SkiaRsParaEmojiCallbacks emojiCbs = makeEmojiCallbacks(fParagraph->fUnicode.get());

        while (!fUnresolvedBlocks.empty()) {
            auto unresolvedRange = fUnresolvedBlocks.front().fText;
            auto unresolvedText = fParagraph->text(unresolvedRange);
            FallbackBlockScanner* scanner = skia_rs_para_core_ols_scanner_new();

            while (true) {
                int32_t cp = -1;
                uint8_t kind = skia_rs_para_core_ols_scanner_next(
                        scanner,
                        reinterpret_cast<const uint8_t*>(unresolvedText.data()),
                        unresolvedText.size(),
                        emojiCbs,
                        &cp);
                if (kind == 0) {  // Exhausted
                    hopelessBlocks.push_back(fUnresolvedBlocks.front());
                    fUnresolvedBlocks.pop_front();
                    break;
                }

                sk_sp<SkTypeface> typeface = nullptr;
                if (kind == 1) {  // Codepoint
                    typeface = fParagraph->fFontCollection->defaultFallback(
                            cp,
                            textStyle.getFontFamilies(),
                            textStyle.getFontStyle(),
                            textStyle.getLocale(),
                            textStyle.getFontArguments());
                } else {  // Emoji
                    typeface = fParagraph->fFontCollection->defaultEmojiFallback(
                            cp, textStyle.getFontStyle(), textStyle.getLocale());
                }

                if (typeface == nullptr) {
                    continue;
                }

                if (!skia_rs_para_core_ols_scanner_mark_typeface(scanner, typeface->uniqueID())) {
                    continue;
                }

                auto resolvedBlocksBefore = fResolvedBlocks.size();
                auto resolved = visitor(typeface);
                if (resolved == Resolved::Everything) {
                    if (hopelessBlocks.empty()) {
                        skia_rs_para_core_ols_scanner_free(scanner);
                        return;
                    } else if (resolvedBlocksBefore < fResolvedBlocks.size()) {
                        resolved = Resolved::Something;
                    } else {
                        resolved = Resolved::Nothing;
                    }
                }

                if (resolved == Resolved::Something) {
                    break;
                }
            }
            skia_rs_para_core_ols_scanner_free(scanner);
        }

        for (auto& block : hopelessBlocks) {
            fUnresolvedBlocks.emplace_front(block);
        }
    }
}

bool OneLineShaper::iterateThroughShapingRegions(const ShapeVisitor& shape) {
    std::vector<SkiaRsParaPlaceholderRegion> phInputs;
    phInputs.reserve(fParagraph->fPlaceholders.size());
    for (const auto& ph : fParagraph->fPlaceholders) {
        phInputs.push_back(SkiaRsParaPlaceholderRegion{
                SkiaRsParaRange{ph.fTextBefore.start, ph.fTextBefore.end},
                SkiaRsParaRange{ph.fRange.start, ph.fRange.end},
        });
    }
    std::vector<SkiaRsParaBidiRegion> bidiInputs;
    bidiInputs.reserve(fParagraph->fBidiRegions.size());
    for (const auto& br : fParagraph->fBidiRegions) {
        bidiInputs.push_back(SkiaRsParaBidiRegion{br.start, br.end, br.level});
    }

    SkiaRsParaShapingSteps steps{};
    skia_rs_para_core_ols_plan_shaping_regions(
            phInputs.data(), phInputs.size(), bidiInputs.data(), bidiInputs.size(), &steps);

    SkScalar advanceX = 0;
    bool ok = true;
    for (size_t i = 0; i < steps.len; ++i) {
        const auto& step = steps.ptr[i];
        if (!step.is_placeholder) {
            TextRange textRange(step.start_or_ph_idx, step.end);
            auto blockRange = fParagraph->findAllBlocks(textRange);
            if (!blockRange.empty()) {
                SkSpan<Block> styleSpan(fParagraph->blocks(blockRange));
                if (!shape(textRange, styleSpan, advanceX, step.start_or_ph_idx, step.bidi_level)) {
                    ok = false;
                    break;
                }
            }
        } else {
            auto& placeholder = fParagraph->fPlaceholders[step.start_or_ph_idx];
            std::vector<sk_sp<SkTypeface>> typefaces = fParagraph->fFontCollection->findTypefaces(
                    placeholder.fTextStyle.getFontFamilies(),
                    placeholder.fTextStyle.getFontStyle(),
                    placeholder.fTextStyle.getFontArguments());
            sk_sp<SkTypeface> typeface = typefaces.empty() ? nullptr : typefaces.front();
            SkFont font(typeface, placeholder.fTextStyle.getFontSize());
            font.setEdging(placeholder.fTextStyle.getFontEdging());
            font.setHinting(placeholder.fTextStyle.getFontHinting());
            font.setSubpixel(placeholder.fTextStyle.getSubpixel());

            const SkShaper::RunHandler::RunInfo runInfo = {
                    font,
                    step.bidi_level,
                    0,
                    "",
                    SkPoint::Make(placeholder.fStyle.fWidth, placeholder.fStyle.fHeight),
                    1,
                    SkShaper::RunHandler::Range(0, placeholder.fRange.width()),
            };
            auto& run = fParagraph->fRuns.emplace_back(this->fParagraph,
                                                       runInfo,
                                                       placeholder.fRange.start,
                                                       0.0f,
                                                       0.0f,
                                                       false,
                                                       fParagraph->fRuns.size(),
                                                       advanceX);
            run.allocateGlyphData(1, /*hasOffsets=*/false);
            run.fGlyphData->glyphs()[0] = 0;
            run.fGlyphData->positions()[0] = {advanceX, 0};
            run.fGlyphData->clusterIndexes()[0] = 0;
            run.fPlaceholderIndex = step.start_or_ph_idx;
            advanceX += placeholder.fStyle.fWidth;
        }
    }

    skia_rs_para_core_ols_free_shaping_steps(steps);
    return ok;
}

bool OneLineShaper::shape() {
    auto limitlessWidth = std::numeric_limits<SkScalar>::max();

    auto result = iterateThroughShapingRegions(
            [this, limitlessWidth](TextRange textRange,
                                   SkSpan<Block> styleSpan,
                                   SkScalar& advanceX,
                                   TextIndex,
                                   uint8_t defaultBidiLevel) {
                auto shaper = SkShapers::HB::ShapeDontWrapOrReorder(fParagraph->fUnicode,
                                                                    SkFontMgr::RefEmpty());
                if (shaper == nullptr) {
                    return false;
                }

                iterateThroughFontStyles(
                        textRange,
                        styleSpan,
                        [this, &shaper, defaultBidiLevel, limitlessWidth, &advanceX](
                                Block block, TArray<SkShaper::Feature> features) {
                            auto blockSpan = SkSpan<Block>(&block, 1);

                            fHeight = block.fStyle.getHeightOverride() ? block.fStyle.getHeight() : 0;
                            fUseHalfLeading = block.fStyle.getHalfLeading();
                            fBaselineShift = block.fStyle.getBaselineShift();
                            fAdvance = SkVector::Make(advanceX, 0);
                            fCurrentText = block.fRange;
                            fUnresolvedBlocks.emplace_back(RunBlock(block.fRange));

                            std::vector<SkiaRsParaShaperFeature> rsFeatures;
                            rsFeatures.reserve(features.size());
                            for (const auto& f : features) {
                                rsFeatures.push_back(
                                        SkiaRsParaShaperFeature{f.tag, f.value, f.start, f.end});
                            }

                            this->matchResolvedFonts(block.fStyle, [&](sk_sp<SkTypeface> typeface) {
                                SkFont font(std::move(typeface), block.fStyle.getFontSize());
                                font.setEdging(block.fStyle.getFontEdging());
                                font.setHinting(block.fStyle.getFontHinting());
                                font.setSubpixel(block.fStyle.getSubpixel());

                                if (fParagraph->paragraphStyle().fakeMissingFontStyles()) {
                                    bool fakeBold = false;
                                    float skewX = 0.0f;
                                    skia_rs_para_core_ols_compute_fake_font_style(
                                            true,
                                            toRsFontStyle(block.fStyle.getFontStyle()),
                                            toRsFontStyle(font.getTypeface()->fontStyle()),
                                            &fakeBold,
                                            &skewX);
                                    font.setEmbolden(fakeBold);
                                    font.setSkewX(skewX);
                                }

                                auto resolvedCount = fResolvedBlocks.size();
                                auto unresolvedCount = fUnresolvedBlocks.size();
                                while (unresolvedCount-- > 0) {
                                    auto unresolvedRange = fUnresolvedBlocks.front().fText;
                                    if (unresolvedRange == EMPTY_TEXT) {
                                        fUnresolvedBlocks.pop_front();
                                        continue;
                                    }
                                    auto unresolvedText = fParagraph->text(unresolvedRange);

                                    SkShaper::TrivialFontRunIterator fontIter(font,
                                                                              unresolvedText.size());
                                    LangIterator langIter(
                                            unresolvedText,
                                            blockSpan,
                                            fParagraph->paragraphStyle().getTextStyle());
                                    SkShaper::TrivialBiDiRunIterator bidiIter(defaultBidiLevel,
                                                                              unresolvedText.size());
                                    auto scriptIter = SkShapers::HB::ScriptRunIterator(
                                            unresolvedText.data(), unresolvedText.size());
                                    fCurrentText = unresolvedRange;

                                    SkiaRsParaShaperFeatures adjustedRs{};
                                    skia_rs_para_core_ols_adjust_features(
                                            rsFeatures.data(),
                                            rsFeatures.size(),
                                            SkiaRsParaRange{unresolvedRange.start,
                                                            unresolvedRange.end},
                                            &adjustedRs);
                                    TArray<SkShaper::Feature> adjustedFeatures(adjustedRs.len);
                                    for (size_t fi = 0; fi < adjustedRs.len; ++fi) {
                                        adjustedFeatures.push_back(SkShaper::Feature{
                                                adjustedRs.ptr[fi].tag,
                                                adjustedRs.ptr[fi].value,
                                                adjustedRs.ptr[fi].start,
                                                adjustedRs.ptr[fi].end,
                                        });
                                    }
                                    skia_rs_para_core_ols_free_features(adjustedRs);

                                    shaper->shape(unresolvedText,
                                                  fontIter,
                                                  bidiIter,
                                                  *scriptIter,
                                                  langIter,
                                                  adjustedFeatures,
                                                  {.width = limitlessWidth},
                                                  this);

                                    fUnresolvedBlocks.pop_front();
                                }

                                if (fUnresolvedBlocks.empty()) {
                                    return Resolved::Everything;
                                } else if (resolvedCount < fResolvedBlocks.size()) {
                                    return Resolved::Something;
                                } else {
                                    return Resolved::Nothing;
                                }
                            });

                            this->finish(block, fHeight, advanceX);
                        });

                return true;
            });

    return result;
}

TextRange OneLineShaper::clusteredText(GlyphRange& glyphs) {
    SkASSERT(glyphs.start < glyphs.end && glyphs.end <= fCurrentRun->size());
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    SkiaRsParaRange g{glyphs.start, glyphs.end};
    SkiaRsParaRange text = skia_rs_para_core_ols_clustered_text(&view, &g);
    glyphs.start = g.start;
    glyphs.end = g.end;
    return TextRange(text.start, text.end);
}

SkUnichar OneLineShaper::getEmojiSequenceStart(SkUnicode* unicode,
                                               const char** begin,
                                               const char* end) {
    size_t len = (*begin < end) ? static_cast<size_t>(end - *begin) : 0;
    size_t consumed = 0;
    int32_t cp = skia_rs_para_core_ols_get_emoji_sequence_start(
            reinterpret_cast<const uint8_t*>(*begin),
            len,
            makeEmojiCallbacks(unicode),
            &consumed);
    if (cp != -1) {
        *begin += consumed;
    }
    return cp;
}

}  // namespace textlayout
}  // namespace skia
