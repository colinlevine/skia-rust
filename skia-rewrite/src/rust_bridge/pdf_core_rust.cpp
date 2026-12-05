/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// C++ bridge for Phase 5.8 (`skia-rs-pdf-core`): replaces the 13 core/font/tag/
// metadata/deflate files in `src/pdf/`:
//   1. SkClusterator.cpp
//   2. SkDeflate.cpp (calls third_party/zlib via callback)
//   3. SkKeyedImage.cpp
//   4. SkPDFTypes.cpp
//   5. SkPDFUtils.cpp
//   6. SkPDFMetadata.cpp
//   7. SkPDFResourceDict.cpp
//   8. SkPDFTag.cpp
//   9. SkPDFFont.cpp
//  10. SkPDFType1Font.cpp
//  11. SkPDFSubsetFont.cpp (calls third_party/harfbuzz)
//  12. SkPDFMakeCIDGlyphWidthsArray.cpp
//  13. SkPDFMakeToUnicodeCmap.cpp

#include "include/codec/SkCodec.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkExecutor.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/docs/SkPDFDocument.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkBitmaskEnum.h"
#include "src/core/SkDescriptor.h"
#include "src/core/SkDevice.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkStreamPriv.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTime.h"
#include "src/core/SkTraceEvent.h"
#include "src/image/SkImage_Base.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/pdf/SkClusterator.h"
#include "src/pdf/SkDeflate.h"
#include "src/pdf/SkKeyedImage.h"
#include "src/pdf/SkPDFBitmap.h"
#include "src/pdf/SkPDFDevice.h"
#include "src/pdf/SkPDFDocumentPriv.h"
#include "src/pdf/SkPDFFont.h"
#include "src/pdf/SkPDFFormXObject.h"
#include "src/pdf/SkPDFGlyphUse.h"
#include "src/pdf/SkPDFGraphicState.h"
#include "src/pdf/SkPDFMakeCIDGlyphWidthsArray.h"
#include "src/pdf/SkPDFMakeToUnicodeCmap.h"
#include "src/pdf/SkPDFMetadata.h"
#include "src/pdf/SkPDFResourceDict.h"
#include "src/pdf/SkPDFSubsetFont.h"
#include "src/pdf/SkPDFTag.h"
#include "src/pdf/SkPDFType1Font.h"
#include "src/pdf/SkPDFTypes.h"
#include "src/pdf/SkPDFUnion.h"
#include "src/pdf/SkPDFUtils.h"
#include "src/text/GlyphRun.h"

#include <zlib.h>

#if defined(SK_PDF_USE_HARFBUZZ_SUBSET)
#include "hb.h"         // NO_G3_REWRITE
#include "hb-subset.h"  // NO_G3_REWRITE
#endif

#if defined(SK_BUILD_FOR_WIN)
#include "src/core/SkLeanWindows.h"
#endif

#include <algorithm>
#include <array>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <ctime>
#include <memory>
#include <new>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// Rust FFI Declarations (`skia-rs-ffi/src/pdf_core.rs`)
// ============================================================================

extern "C" {

struct SkiaRsPdfBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

void skia_rs_pdf_bytes_free(SkiaRsPdfBytes bytes);

// 1. Clusterator
struct SkiaRsPdfClusterInfo {
    uint32_t text_offset;
    uint32_t text_byte_len;
    uint32_t glyph_index;
    uint32_t glyph_count;
    bool has_text;
    bool valid;
};

bool skia_rs_pdf_clusterator_is_reversed(const uint32_t* clusters, uint32_t count);
SkiaRsPdfClusterInfo skia_rs_pdf_clusterator_next(const uint32_t* clusters,
                                                  bool has_utf8_text,
                                                  uint32_t glyph_count,
                                                  uint32_t text_byte_length,
                                                  uint32_t* current_glyph_index);

// 2. Deflate
struct SkiaRsPdfDeflateBuffer;
using SkiaRsPdfDeflateChunkCb = void (*)(void* ctx, const uint8_t* data, size_t len);

SkiaRsPdfDeflateBuffer* skia_rs_pdf_deflate_new(bool has_output,
                                                int32_t compression_level,
                                                bool gzip);
int32_t skia_rs_pdf_deflate_window_bits(const SkiaRsPdfDeflateBuffer* buf);
bool skia_rs_pdf_deflate_write(SkiaRsPdfDeflateBuffer* buf,
                               const uint8_t* data,
                               size_t len,
                               SkiaRsPdfDeflateChunkCb flush_cb,
                               void* ctx);
bool skia_rs_pdf_deflate_finalize(SkiaRsPdfDeflateBuffer* buf,
                                  SkiaRsPdfDeflateChunkCb finish_cb,
                                  void* ctx);
size_t skia_rs_pdf_deflate_bytes_written(const SkiaRsPdfDeflateBuffer* buf);
void skia_rs_pdf_deflate_free(SkiaRsPdfDeflateBuffer* buf);

// 3. KeyedImage
struct SkiaRsPdfIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct SkiaRsPdfBitmapKey {
    SkiaRsPdfIRect subset;
    uint32_t id;
};

SkiaRsPdfBitmapKey skia_rs_pdf_bitmap_key_from_image(bool has_image,
                                                     bool has_bitmap,
                                                     SkiaRsPdfIRect bounds,
                                                     int32_t origin_x,
                                                     int32_t origin_y,
                                                     uint32_t gen_id,
                                                     uint32_t unique_id);
bool skia_rs_pdf_subset_bitmap_key(SkiaRsPdfBitmapKey orig_key,
                                   SkiaRsPdfIRect img_bounds,
                                   SkiaRsPdfIRect subset,
                                   SkiaRsPdfIRect* out_intersected,
                                   SkiaRsPdfBitmapKey* out_new_key);

// 4. Types
bool skia_rs_pdf_is_valid_name(const uint8_t* name, size_t len);
SkiaRsPdfBytes skia_rs_pdf_write_name_escaped(const uint8_t* name, size_t len);
SkiaRsPdfBytes skia_rs_pdf_write_byte_string(const uint8_t* data, size_t len);
SkiaRsPdfBytes skia_rs_pdf_write_text_string(const uint8_t* data,
                                             size_t len,
                                             bool* out_valid_utf8);
SkiaRsPdfBytes skia_rs_pdf_write_indirect_ref(int32_t obj_num);
bool skia_rs_pdf_should_compress_stream(int32_t compression_level,
                                        bool compress_enabled,
                                        size_t raw_len);
bool skia_rs_pdf_should_use_compressed(size_t raw_len, size_t compressed_len);

// 5. Utils
const char* skia_rs_pdf_blend_mode_name(int32_t mode);
size_t skia_rs_pdf_color_to_decimal(uint8_t value, uint8_t* out_buf);
size_t skia_rs_pdf_color_to_decimal_f(float value, uint8_t* out_buf);
SkiaRsPdfBytes skia_rs_pdf_move_to(float x, float y);
SkiaRsPdfBytes skia_rs_pdf_append_line(float x, float y);
SkiaRsPdfBytes skia_rs_pdf_append_rectangle(float left, float top, float right, float bottom);
SkiaRsPdfBytes skia_rs_pdf_close_path();
SkiaRsPdfBytes skia_rs_pdf_paint_path(uint32_t style, uint32_t fill_type);
SkiaRsPdfBytes skia_rs_pdf_apply_graphic_state(int32_t object_index);
SkiaRsPdfBytes skia_rs_pdf_apply_pattern(int32_t object_index);
SkiaRsPdfBytes skia_rs_pdf_append_transform(const float* affine);

struct SkiaRsPdfContourBuffer;
SkiaRsPdfContourBuffer* skia_rs_pdf_contour_new(bool preserve_empty_verbs,
                                                bool discard_empty_area);
void skia_rs_pdf_contour_move(SkiaRsPdfContourBuffer* cb, float x0, float y0);
void skia_rs_pdf_contour_line(SkiaRsPdfContourBuffer* cb,
                              float x0, float y0, float x1, float y1);
void skia_rs_pdf_contour_quad(SkiaRsPdfContourBuffer* cb,
                              float x0, float y0, float x1, float y1, float x2, float y2);
void skia_rs_pdf_contour_conic_quad(SkiaRsPdfContourBuffer* cb,
                                    float x0, float y0, float x1, float y1, float x2, float y2);
void skia_rs_pdf_contour_cubic(SkiaRsPdfContourBuffer* cb,
                               float x0, float y0, float x1, float y1,
                               float x2, float y2, float x3, float y3);
void skia_rs_pdf_contour_close(SkiaRsPdfContourBuffer* cb);
SkiaRsPdfBytes skia_rs_pdf_contour_finish(SkiaRsPdfContourBuffer* cb, bool* out_wrote_content);

// 6. Metadata
struct SkiaRsPdfDateTime {
    int16_t time_zone_minutes;
    uint16_t year;
    uint8_t month;
    uint8_t day_of_week;
    uint8_t day;
    uint8_t hour;
    uint8_t minute;
    uint8_t second;
};

struct SkiaRsPdfMetadataFields {
    const uint8_t* title_ptr;
    size_t title_len;
    const uint8_t* author_ptr;
    size_t author_len;
    const uint8_t* subject_ptr;
    size_t subject_len;
    const uint8_t* keywords_ptr;
    size_t keywords_len;
    const uint8_t* creator_ptr;
    size_t creator_len;
    const uint8_t* producer_ptr;
    size_t producer_len;
    SkiaRsPdfDateTime creation;
    SkiaRsPdfDateTime modified;
};

bool skia_rs_pdf_date_is_zero(const SkiaRsPdfDateTime* dt);
SkiaRsPdfBytes skia_rs_pdf_format_date(const SkiaRsPdfDateTime* dt);
SkiaRsPdfBytes skia_rs_pdf_escape_xml(const uint8_t* input_ptr,
                                      size_t input_len,
                                      const uint8_t* before_ptr,
                                      size_t before_len,
                                      const uint8_t* after_ptr,
                                      size_t after_len);
void skia_rs_pdf_create_uuid(const SkiaRsPdfMetadataFields* meta,
                             double msec,
                             const SkiaRsPdfDateTime* now,
                             uint8_t* out_uuid);
SkiaRsPdfBytes skia_rs_pdf_make_xmp_xml(const SkiaRsPdfMetadataFields* meta,
                                        const uint8_t* doc_uuid,
                                        const uint8_t* instance_uuid);

// 7. ResourceDict
SkiaRsPdfBytes skia_rs_pdf_write_resource_name(uint32_t res_type, int32_t key);
SkiaRsPdfBytes skia_rs_pdf_format_resource_name(uint32_t res_type, int32_t key);
const char* skia_rs_pdf_resource_type_dict_key(uint32_t res_type);

// 8. Tag
struct SkiaRsPdfStructTree;
SkiaRsPdfBytes skia_rs_pdf_tag_string_from_elem_id(int32_t elem_id);
SkiaRsPdfStructTree* skia_rs_pdf_tag_tree_new(int32_t outline_mode);
void skia_rs_pdf_tag_tree_free(SkiaRsPdfStructTree* tree);
size_t skia_rs_pdf_tag_tree_add_elem(SkiaRsPdfStructTree* tree,
                                     bool has_parent,
                                     size_t parent_idx,
                                     int32_t elem_id,
                                     const uint8_t* type_ptr,
                                     size_t type_len,
                                     const uint8_t* alt_ptr,
                                     size_t alt_len,
                                     const uint8_t* lang_ptr,
                                     size_t lang_len,
                                     const int32_t* attr_ids_ptr,
                                     size_t attr_ids_len,
                                     bool parent_want_title,
                                     bool* out_want_title);
bool skia_rs_pdf_tag_tree_create_mark(SkiaRsPdfStructTree* tree,
                                      int32_t elem_id,
                                      uint32_t page_index,
                                      int32_t* struct_parents_key,
                                      size_t* out_elem_idx,
                                      size_t* out_mark_idx);
int32_t skia_rs_pdf_tag_tree_mark_mcid(const SkiaRsPdfStructTree* tree,
                                       size_t elem_idx,
                                       size_t mark_idx);
int32_t skia_rs_pdf_tag_tree_mark_elem_id(const SkiaRsPdfStructTree* tree, size_t elem_idx);
SkiaRsPdfBytes skia_rs_pdf_tag_tree_mark_struct_type(const SkiaRsPdfStructTree* tree,
                                                     size_t elem_idx);
void skia_rs_pdf_tag_tree_mark_accumulate(SkiaRsPdfStructTree* tree,
                                          size_t elem_idx,
                                          size_t mark_idx,
                                          float x,
                                          float y);
void skia_rs_pdf_tag_tree_set_content_stream_ref(SkiaRsPdfStructTree* tree,
                                                 int32_t key,
                                                 int32_t ref_num);
int32_t skia_rs_pdf_tag_tree_get_content_stream_ref(const SkiaRsPdfStructTree* tree, int32_t key);
int32_t skia_rs_pdf_tag_tree_create_struct_parent_key(SkiaRsPdfStructTree* tree,
                                                      int32_t elem_id,
                                                      uint32_t page_index,
                                                      int32_t content_item_ref);
int32_t skia_rs_pdf_tag_tree_get_content_item_ref(const SkiaRsPdfStructTree* tree, int32_t key);
void skia_rs_pdf_tag_tree_add_title(SkiaRsPdfStructTree* tree,
                                    int32_t elem_id,
                                    const uint8_t* title_ptr,
                                    size_t title_len);
SkiaRsPdfBytes skia_rs_pdf_tag_tree_root_language(const SkiaRsPdfStructTree* tree);

struct SkiaRsPdfTagKid {
    uint8_t kind;
    bool has_page_index;
    bool has_stm_ref;
    int32_t val_a;
    int32_t val_b;
    uint32_t page_index;
};

struct SkiaRsPdfTagEmitElem {
    size_t elem_idx;
    int32_t self_ref;
    int32_t parent_ref;
    const uint8_t* struct_type_ptr;
    size_t struct_type_len;
    const uint8_t* alt_ptr;
    size_t alt_len;
    const uint8_t* lang_ptr;
    size_t lang_len;
    bool has_pg_page;
    uint32_t pg_page_index;
    const SkiaRsPdfTagKid* kids_ptr;
    size_t kids_len;
    const uint8_t* id_ptr;
    size_t id_len;
};

struct SkiaRsPdfParentTreePair {
    int32_t key;
    int32_t ref_num;
};

struct SkiaRsPdfIdTreePair {
    const uint8_t* id_ptr;
    size_t id_len;
    int32_t ref_num;
};

struct SkiaRsPdfTagEmitCallbacks {
    int32_t (*reserve_ref)(void* ctx);
    int32_t (*emit_struct_elem)(void* ctx, const SkiaRsPdfTagEmitElem* elem);
    int32_t (*emit_mcid_array)(void* ctx, const int32_t* refs, size_t len);
    int32_t (*emit_parent_tree)(void* ctx, const SkiaRsPdfParentTreePair* pairs, size_t len);
    int32_t (*emit_id_tree)(void* ctx, const SkiaRsPdfIdTreePair* pairs, size_t len);
    int32_t (*emit_root)(void* ctx,
                         int32_t root_ref,
                         int32_t root_elem_ref,
                         int32_t parent_tree_next_key,
                         int32_t parent_tree_ref,
                         bool has_id_tree,
                         int32_t id_tree_ref);
};

int32_t skia_rs_pdf_tag_tree_emit_root(SkiaRsPdfStructTree* tree,
                                       const SkiaRsPdfTagEmitCallbacks* callbacks,
                                       void* ctx);

struct SkiaRsPdfOutlineEntry {
    int32_t self_ref;
    const uint8_t* title_ptr;
    size_t title_len;
    bool has_dest;
    uint32_t dest_page_index;
    float dest_x;
    float dest_y;
    int32_t parent_ref;
    bool has_se;
    int32_t se_ref;
    bool has_prev;
    int32_t prev_ref;
    bool has_next;
    int32_t next_ref;
    bool has_children;
    int32_t first_ref;
    int32_t last_ref;
    size_t count;
    bool se_before_parent;
};

struct SkiaRsPdfOutlineEmitCallbacks {
    int32_t (*reserve_ref)(void* ctx);
    void (*emit_entry)(void* ctx, const SkiaRsPdfOutlineEntry* entry);
    int32_t (*emit_root)(void* ctx,
                         int32_t outline_ref,
                         int32_t first_ref,
                         int32_t last_ref,
                         size_t count);
};

int32_t skia_rs_pdf_tag_tree_make_outline(const SkiaRsPdfStructTree* tree,
                                          const SkiaRsPdfOutlineEmitCallbacks* callbacks,
                                          void* ctx);

// 9. CID Glyph Widths
using SkiaRsPdfCidRunCb = void (*)(void* ctx, uint16_t first_gid, uint16_t last_gid, float adv);
using SkiaRsPdfCidRangeCb =
        void (*)(void* ctx, uint16_t first_gid, const float* widths, size_t count);

void skia_rs_pdf_compute_cid_widths(const uint16_t* glyph_ids,
                                    const float* raw_advances,
                                    size_t count,
                                    uint16_t em_size,
                                    int32_t* out_default_advance,
                                    SkiaRsPdfCidRunCb run_cb,
                                    SkiaRsPdfCidRangeCb range_cb,
                                    void* ctx);

// 10. ToUnicode CMap
struct SkiaRsPdfUnicodeExEntry {
    uint16_t glyph_id;
    const uint8_t* utf8_ptr;
    size_t utf8_len;
};

using SkiaRsPdfSubsetHasCb = bool (*)(void* ctx, uint16_t gid);

SkiaRsPdfBytes skia_rs_pdf_append_cmap_sections(const int32_t* glyph_to_unicode,
                                                size_t glyph_to_unicode_len,
                                                const SkiaRsPdfUnicodeExEntry* ex_entries,
                                                size_t ex_len,
                                                SkiaRsPdfSubsetHasCb subset_has_cb,
                                                void* subset_ctx,
                                                bool multi_byte_glyphs,
                                                uint16_t first_glyph_id,
                                                uint16_t last_glyph_id);

SkiaRsPdfBytes skia_rs_pdf_make_tounicode_cmap(const int32_t* glyph_to_unicode,
                                               size_t glyph_to_unicode_len,
                                               const SkiaRsPdfUnicodeExEntry* ex_entries,
                                               size_t ex_len,
                                               SkiaRsPdfSubsetHasCb subset_has_cb,
                                               void* subset_ctx,
                                               bool multi_byte_glyphs,
                                               uint16_t first_glyph_id,
                                               uint16_t last_glyph_id);

// 11. Type1 Font
struct SkiaRsPdfType1Converted {
    SkiaRsPdfBytes data;
    size_t header_len;
    size_t data_len;
    size_t trailer_len;
    bool ok;
};

SkiaRsPdfType1Converted skia_rs_pdf_convert_type1_font_stream(const uint8_t* src, size_t len);
float skia_rs_pdf_from_font_units(float scaled, uint16_t em_size);

// 12 & 13. Font & SubsetFont
bool skia_rs_pdf_font_can_embed(uint8_t metrics_flags);
bool skia_rs_pdf_font_can_subset(uint8_t metrics_flags);
uint8_t skia_rs_pdf_font_resolve_type(uint8_t metrics_flags,
                                      uint8_t metrics_font_type,
                                      bool has_mask_filter,
                                      bool can_subset_table_based);
void skia_rs_pdf_font_compute_resource_range(uint8_t base_font_type,
                                             bool glyph_is_empty,
                                             bool glyph_has_unmodified_path,
                                             uint16_t gid,
                                             int32_t typeface_glyph_count,
                                             uint8_t* out_effective_type,
                                             uint16_t* out_subset_code,
                                             uint16_t* out_first_nonzero,
                                             uint16_t* out_last_glyph);

struct SkiaRsPdfCommonFontDesc {
    uint32_t flags;
    float ascent;
    float descent;
    float stem_v;
    float cap_height;
    int16_t italic_angle;
    float bbox_left;
    float bbox_bottom;
    float bbox_right;
    float bbox_top;
    bool has_missing_width;
    float missing_width;
};

SkiaRsPdfCommonFontDesc skia_rs_pdf_font_common_descriptor(uint32_t style_flags,
                                                           int16_t ascent,
                                                           int16_t descent,
                                                           int16_t stem_v,
                                                           int16_t cap_height,
                                                           int16_t italic_angle,
                                                           int32_t bbox_left,
                                                           int32_t bbox_top,
                                                           int32_t bbox_right,
                                                           int32_t bbox_bottom,
                                                           uint16_t em_size,
                                                           int16_t default_width);

const char* skia_rs_pdf_type3_stretch_name(int32_t font_style_width);
int32_t skia_rs_pdf_type3_font_weight(int32_t font_style_weight);
SkiaRsPdfBytes skia_rs_pdf_type3_char_name(uint16_t gid);
SkiaRsPdfBytes skia_rs_pdf_format_glyph_width_and_bbox(
        float width, int32_t left, int32_t top, int32_t right, int32_t bottom);
SkiaRsPdfBytes skia_rs_pdf_format_type3_drawable_charproc(float advance_x,
                                                          const uint8_t* char_name_ptr,
                                                          size_t char_name_len);
SkiaRsPdfBytes skia_rs_pdf_format_type3_color_bitmap_charproc(float advance_x,
                                                              int32_t img_width,
                                                              int32_t img_height,
                                                              int32_t offset_x,
                                                              int32_t offset_y,
                                                              float bitmap_scale,
                                                              const uint8_t* char_name_ptr,
                                                              size_t char_name_len);
SkiaRsPdfBytes skia_rs_pdf_format_type3_gray_bitmap_charproc(float advance_x,
                                                             int32_t box_left,
                                                             int32_t box_top,
                                                             int32_t box_right,
                                                             int32_t box_bottom,
                                                             float bitmap_scale,
                                                             int32_t offset_x,
                                                             int32_t offset_y,
                                                             int32_t smask_gs_ref,
                                                             int32_t img_width,
                                                             int32_t img_height);
void skia_rs_pdf_expand_bw_mask_to_gray8(const uint8_t* src,
                                         size_t width,
                                         size_t height,
                                         size_t src_row_bytes,
                                         uint8_t* dst);
bool skia_rs_pdf_can_subset_table_based_version(uint32_t major, uint32_t minor, uint32_t micro);
uint32_t skia_rs_pdf_harfbuzz_subset_flags(bool retain_zero_glyph);

}  // extern "C"

namespace {

inline void write_and_free_bytes(SkWStream* stream, SkiaRsPdfBytes bytes) {
    if (bytes.ptr && bytes.len > 0) {
        stream->write(bytes.ptr, bytes.len);
    }
    skia_rs_pdf_bytes_free(bytes);
}

inline SkString skstring_and_free_bytes(SkiaRsPdfBytes bytes) {
    SkString out;
    if (bytes.ptr && bytes.len > 0) {
        out.set(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
    }
    skia_rs_pdf_bytes_free(bytes);
    return out;
}

inline SkiaRsPdfDateTime to_ffi_date(const SkPDF::DateTime& dt) {
    return SkiaRsPdfDateTime{
            dt.fTimeZoneMinutes,
            dt.fYear,
            dt.fMonth,
            dt.fDayOfWeek,
            dt.fDay,
            dt.fHour,
            dt.fMinute,
            dt.fSecond,
    };
}

inline SkiaRsPdfMetadataFields to_ffi_metadata(const SkPDF::Metadata& m) {
    return SkiaRsPdfMetadataFields{
            reinterpret_cast<const uint8_t*>(m.fTitle.c_str()),
            m.fTitle.size(),
            reinterpret_cast<const uint8_t*>(m.fAuthor.c_str()),
            m.fAuthor.size(),
            reinterpret_cast<const uint8_t*>(m.fSubject.c_str()),
            m.fSubject.size(),
            reinterpret_cast<const uint8_t*>(m.fKeywords.c_str()),
            m.fKeywords.size(),
            reinterpret_cast<const uint8_t*>(m.fCreator.c_str()),
            m.fCreator.size(),
            reinterpret_cast<const uint8_t*>(m.fProducer.c_str()),
            m.fProducer.size(),
            to_ffi_date(m.fCreation),
            to_ffi_date(m.fModified),
    };
}

}  // namespace

// ============================================================================
// 1. SkClusterator (src/pdf/SkClusterator.cpp)
// ============================================================================

SkClusterator::SkClusterator(const sktext::GlyphRun& run)
        : fClusters(run.clusters().data())
        , fUtf8Text(run.text().data())
        , fGlyphCount(SkToU32(run.glyphsIDs().size()))
        , fTextByteLength(SkToU32(run.text().size()))
        , fReversedChars(fClusters ? skia_rs_pdf_clusterator_is_reversed(fClusters, fGlyphCount)
                                   : false) {
    if (fClusters) {
        SkASSERT(fUtf8Text && fTextByteLength > 0 && fGlyphCount > 0);
    } else {
        SkASSERT(!fUtf8Text && fTextByteLength == 0);
    }
}

SkClusterator::Cluster SkClusterator::next() {
    SkiaRsPdfClusterInfo info = skia_rs_pdf_clusterator_next(
            fClusters, fUtf8Text != nullptr, fGlyphCount, fTextByteLength, &fCurrentGlyphIndex);
    if (!info.valid) {
        return Cluster{nullptr, 0, 0, 0};
    }
    if (!info.has_text) {
        return Cluster{nullptr, 0, info.glyph_index, info.glyph_count};
    }
    return Cluster{fUtf8Text + info.text_offset, info.text_byte_len, info.glyph_index,
                   info.glyph_count};
}

// ============================================================================
// 2. SkDeflate (src/pdf/SkDeflate.cpp — calls third_party/zlib)
// ============================================================================

namespace {

template <typename T>
void* pdf_zlib_alloc_func(void*, T items, T size) {
    if (!SkTFitsIn<size_t>(size)) {
        return nullptr;
    }
    const size_t maxItems = SIZE_MAX / size;
    if (maxItems < items) {
        return nullptr;
    }
    return sk_calloc_throw(SkToSizeT(items) * SkToSizeT(size));
}

void pdf_zlib_free_func(void*, void* address) { sk_free(address); }

constexpr size_t kDeflateOutputBufferSize = 4224;

void do_zlib_deflate(int flush,
                     z_stream* zStream,
                     SkWStream* out,
                     const uint8_t* inBuffer,
                     size_t inBufferSize) {
    zStream->next_in = const_cast<unsigned char*>(inBuffer);
    zStream->avail_in = SkToInt(inBufferSize);
    unsigned char outBuffer[kDeflateOutputBufferSize];
    SkDEBUGCODE(int returnValue;)
    do {
        zStream->next_out = outBuffer;
        zStream->avail_out = sizeof(outBuffer);
        SkDEBUGCODE(returnValue =) deflate(zStream, flush);
        SkASSERT(!zStream->msg);
        out->write(outBuffer, sizeof(outBuffer) - zStream->avail_out);
    } while (zStream->avail_in || !zStream->avail_out);
    SkASSERT(flush == Z_FINISH ? returnValue == Z_STREAM_END : returnValue == Z_OK);
}

}  // namespace

struct SkDeflateWStream::Impl {
    raw_ptr<SkWStream> fOut;
    SkiaRsPdfDeflateBuffer* fRustBuf = nullptr;
    z_stream fZStream{};

    ~Impl() {
        if (fRustBuf) {
            skia_rs_pdf_deflate_free(fRustBuf);
            fRustBuf = nullptr;
        }
    }

    static void NoFlushCb(void* ctx, const uint8_t* data, size_t len) {
        auto* impl = static_cast<Impl*>(ctx);
        do_zlib_deflate(Z_NO_FLUSH, &impl->fZStream, impl->fOut, data, len);
    }

    static void FinishCb(void* ctx, const uint8_t* data, size_t len) {
        auto* impl = static_cast<Impl*>(ctx);
        do_zlib_deflate(Z_FINISH, &impl->fZStream, impl->fOut, data, len);
    }
};

SkDeflateWStream::SkDeflateWStream(SkWStream* out, int compressionLevel, bool gzip)
        : fImpl(std::make_unique<SkDeflateWStream::Impl>()) {
    SkASSERT(compressionLevel != 0);
    fImpl->fOut = out;
    fImpl->fRustBuf = skia_rs_pdf_deflate_new(out != nullptr, compressionLevel, gzip);
    if (!fImpl->fOut) {
        return;
    }
    fImpl->fZStream.next_in = nullptr;
    fImpl->fZStream.zalloc = &pdf_zlib_alloc_func;
    fImpl->fZStream.zfree = &pdf_zlib_free_func;
    fImpl->fZStream.opaque = nullptr;
    SkASSERT(compressionLevel <= 9 && compressionLevel >= -1);
    int windowBits = skia_rs_pdf_deflate_window_bits(fImpl->fRustBuf);
    SkDEBUGCODE(int r =)
    deflateInit2(&fImpl->fZStream, compressionLevel, Z_DEFLATED, windowBits, 8, Z_DEFAULT_STRATEGY);
    SkASSERT(Z_OK == r);
}

SkDeflateWStream::~SkDeflateWStream() { this->finalize(); }

void SkDeflateWStream::finalize() {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (!fImpl->fOut) {
        return;
    }
    if (skia_rs_pdf_deflate_finalize(fImpl->fRustBuf, &Impl::FinishCb, fImpl.get())) {
        (void)deflateEnd(&fImpl->fZStream);
    }
    fImpl->fOut = nullptr;
}

bool SkDeflateWStream::write(const void* void_buffer, size_t len) {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (!fImpl->fOut) {
        return false;
    }
    return skia_rs_pdf_deflate_write(fImpl->fRustBuf,
                                     static_cast<const uint8_t*>(void_buffer),
                                     len,
                                     &Impl::NoFlushCb,
                                     fImpl.get());
}

size_t SkDeflateWStream::bytesWritten() const {
    return skia_rs_pdf_deflate_bytes_written(fImpl->fRustBuf);
}

// ============================================================================
// 3. SkKeyedImage (src/pdf/SkKeyedImage.cpp)
// ============================================================================

namespace {

inline SkiaRsPdfIRect to_ffi_irect(const SkIRect& r) {
    return SkiaRsPdfIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkIRect from_ffi_irect(const SkiaRsPdfIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkiaRsPdfBitmapKey to_ffi_key(const SkBitmapKey& k) {
    return SkiaRsPdfBitmapKey{to_ffi_irect(k.fSubset), k.fID};
}

inline SkBitmapKey from_ffi_key(const SkiaRsPdfBitmapKey& k) {
    return SkBitmapKey{from_ffi_irect(k.subset), k.id};
}

}  // namespace

SkBitmapKey SkBitmapKeyFromImage(const SkImage* image) {
    if (!image) {
        return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(
                false, false, {0, 0, 0, 0}, 0, 0, 0, 0));
    }
    if (const SkBitmap* bm = as_IB(image)->onPeekBitmap()) {
        SkIPoint o = bm->pixelRefOrigin();
        return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(
                true, true, to_ffi_irect(image->bounds()), o.x(), o.y(), bm->getGenerationID(), 0));
    }
    return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(
            true, false, to_ffi_irect(image->bounds()), 0, 0, 0, image->uniqueID()));
}

SkKeyedImage::SkKeyedImage(sk_sp<SkImage> i) : fImage(std::move(i)) {
    fKey = SkBitmapKeyFromImage(fImage.get());
}

SkKeyedImage::SkKeyedImage(const SkBitmap& bm) : fImage(bm.asImage()) {
    if (fImage) {
        fKey = {bm.getSubset(), bm.getGenerationID()};
    }
}

SkKeyedImage SkKeyedImage::subset(SkIRect subset) const {
    SkKeyedImage img;
    if (fImage) {
        SkiaRsPdfIRect inter{};
        SkiaRsPdfBitmapKey newKey{};
        if (skia_rs_pdf_subset_bitmap_key(
                    to_ffi_key(fKey),
                    to_ffi_irect(fImage->bounds()),
                    to_ffi_irect(subset),
                    &inter,
                    &newKey)) {
            img.fImage = fImage->makeSubset(nullptr, from_ffi_irect(inter), {});
            if (img.fImage) {
                img.fKey = from_ffi_key(newKey);
            }
        }
    }
    return img;
}

sk_sp<SkImage> SkKeyedImage::release() {
    sk_sp<SkImage> image = std::move(fImage);
    SkASSERT(nullptr == fImage);
    fKey = {{0, 0, 0, 0}, 0};
    return image;
}

// ============================================================================
// 4. SkPDFTypes (src/pdf/SkPDFTypes.cpp)
// ============================================================================

SkPDFUnion::SkPDFUnion(Type t, int32_t v) : fIntValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, bool v) : fBoolValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, SkScalar v) : fScalarValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, const char* v) : fStaticString(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, SkString v) : fSkString(std::move(v)), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, PDFObject v) : fObject(std::move(v)), fType(t) {}

SkPDFUnion::~SkPDFUnion() {
    switch (fType) {
        case Type::kNameSkS:
        case Type::kByteStringSkS:
        case Type::kTextStringSkS:
            fSkString.~SkString();
            return;
        case Type::kObject:
            fObject.~PDFObject();
            return;
        default:
            return;
    }
}

SkPDFUnion::SkPDFUnion(SkPDFUnion&& that) : fType(that.fType) {
    SkASSERT(this != &that);

    switch (fType) {
        case Type::kDestroyed:
            break;
        case Type::kInt:
        case Type::kColorComponent:
        case Type::kRef:
            fIntValue = that.fIntValue;
            break;
        case Type::kBool:
            fBoolValue = that.fBoolValue;
            break;
        case Type::kColorComponentF:
        case Type::kScalar:
            fScalarValue = that.fScalarValue;
            break;
        case Type::kName:
        case Type::kByteString:
        case Type::kTextString:
            fStaticString = that.fStaticString;
            break;
        case Type::kNameSkS:
        case Type::kByteStringSkS:
        case Type::kTextStringSkS:
            new (&fSkString) SkString(std::move(that.fSkString));
            break;
        case Type::kObject:
            new (&fObject) PDFObject(std::move(that.fObject));
            break;
        default:
            SkDEBUGFAIL("SkPDFUnion::SkPDFUnion with bad type");
    }
    that.fType = Type::kDestroyed;
}

SkPDFUnion& SkPDFUnion::operator=(SkPDFUnion&& that) {
    if (this != &that) {
        this->~SkPDFUnion();
        new (this) SkPDFUnion(std::move(that));
    }
    return *this;
}

bool SkPDFUnion::isName() const {
    return Type::kName == fType || Type::kNameSkS == fType;
}

#ifdef SK_DEBUG
static bool is_valid_name_debug(const char* n) {
    return skia_rs_pdf_is_valid_name(reinterpret_cast<const uint8_t*>(n), strlen(n));
}
#endif

void SkPDFWriteTextString(SkWStream* wStream, const char* cin, size_t len) {
    SkDEBUGCODE(static const size_t kMaxLen = 65535;)
    SkASSERT(len <= kMaxLen);
    bool validUtf8 = true;
    SkiaRsPdfBytes bytes =
            skia_rs_pdf_write_text_string(reinterpret_cast<const uint8_t*>(cin), len, &validUtf8);
    if (!validUtf8) {
        SkDebugf("Invalid UTF8: %.*s\n", (int)len, cin);
    }
    write_and_free_bytes(wStream, bytes);
}

void SkPDFWriteByteString(SkWStream* wStream, const char* cin, size_t len) {
    SkDEBUGCODE(static const size_t kMaxLen = 65535;)
    SkASSERT(len <= kMaxLen);
    write_and_free_bytes(
            wStream, skia_rs_pdf_write_byte_string(reinterpret_cast<const uint8_t*>(cin), len));
}

void SkPDFUnion::emitObject(SkWStream* stream) const {
    switch (fType) {
        case Type::kInt:
            stream->writeDecAsText(fIntValue);
            return;
        case Type::kColorComponent:
            SkPDFUtils::AppendColorComponent(SkToU8(fIntValue), stream);
            return;
        case Type::kColorComponentF:
            SkPDFUtils::AppendColorComponentF(fScalarValue, stream);
            return;
        case Type::kBool:
            stream->writeText(fBoolValue ? "true" : "false");
            return;
        case Type::kScalar:
            SkPDFUtils::AppendScalar(fScalarValue, stream);
            return;
        case Type::kName:
            stream->writeText("/");
            SkASSERT(is_valid_name_debug(fStaticString));
            stream->writeText(fStaticString);
            return;
        case Type::kByteString:
            SkASSERT(fStaticString);
            SkPDFWriteByteString(stream, fStaticString, strlen(fStaticString));
            return;
        case Type::kTextString:
            SkASSERT(fStaticString);
            SkPDFWriteTextString(stream, fStaticString, strlen(fStaticString));
            return;
        case Type::kNameSkS:
            write_and_free_bytes(
                    stream,
                    skia_rs_pdf_write_name_escaped(
                            reinterpret_cast<const uint8_t*>(fSkString.c_str()),
                            strlen(fSkString.c_str())));
            return;
        case Type::kByteStringSkS:
            SkPDFWriteByteString(stream, fSkString.c_str(), fSkString.size());
            return;
        case Type::kTextStringSkS:
            SkPDFWriteTextString(stream, fSkString.c_str(), fSkString.size());
            return;
        case Type::kObject:
            fObject->emitObject(stream);
            return;
        case Type::kRef:
            SkASSERT(fIntValue >= 0);
            write_and_free_bytes(stream, skia_rs_pdf_write_indirect_ref(fIntValue));
            return;
        default:
            SkDEBUGFAIL("SkPDFUnion::emitObject with bad type");
    }
}

SkPDFUnion SkPDFUnion::Int(int32_t value) { return SkPDFUnion(Type::kInt, value); }
SkPDFUnion SkPDFUnion::ColorComponent(uint8_t value) {
    return SkPDFUnion(Type::kColorComponent, SkTo<int32_t>(value));
}
SkPDFUnion SkPDFUnion::ColorComponentF(float value) {
    return SkPDFUnion(Type::kColorComponentF, value);
}
SkPDFUnion SkPDFUnion::Bool(bool value) { return SkPDFUnion(Type::kBool, value); }
SkPDFUnion SkPDFUnion::Scalar(SkScalar value) { return SkPDFUnion(Type::kScalar, value); }
SkPDFUnion SkPDFUnion::Name(const char* value) {
    SkASSERT(value);
    SkASSERT(is_valid_name_debug(value));
    return SkPDFUnion(Type::kName, value);
}
SkPDFUnion SkPDFUnion::ByteString(const char* value) {
    SkASSERT(value);
    return SkPDFUnion(Type::kByteString, value);
}
SkPDFUnion SkPDFUnion::TextString(const char* value) {
    SkASSERT(value);
    return SkPDFUnion(Type::kTextString, value);
}
SkPDFUnion SkPDFUnion::Name(SkString s) { return SkPDFUnion(Type::kNameSkS, std::move(s)); }
SkPDFUnion SkPDFUnion::ByteString(SkString s) {
    return SkPDFUnion(Type::kByteStringSkS, std::move(s));
}
SkPDFUnion SkPDFUnion::TextString(SkString s) {
    return SkPDFUnion(Type::kTextStringSkS, std::move(s));
}
SkPDFUnion SkPDFUnion::Object(std::unique_ptr<SkPDFObject> objSp) {
    SkASSERT(objSp.get());
    return SkPDFUnion(Type::kObject, std::move(objSp));
}
SkPDFUnion SkPDFUnion::Ref(SkPDFIndirectReference ref) {
    SkASSERT(ref.fValue > 0);
    return SkPDFUnion(Type::kRef, SkTo<int32_t>(ref.fValue));
}

SkPDFArray::SkPDFArray() {}
SkPDFArray::~SkPDFArray() {}
size_t SkPDFArray::size() const { return fValues.size(); }
void SkPDFArray::reserve(int length) { fValues.reserve(length); }

void SkPDFArray::emitObject(SkWStream* stream) const {
    stream->writeText("[");
    for (size_t i = 0; i < fValues.size(); i++) {
        fValues[i].emitObject(stream);
        if (i + 1 < fValues.size()) {
            stream->writeText(" ");
        }
    }
    stream->writeText("]");
}

void SkPDFOptionalArray::emitObject(SkWStream* stream) const {
    if (this->size() == 1) {
        this->values()[0].emitObject(stream);
    } else {
        this->SkPDFArray::emitObject(stream);
    }
}

void SkPDFArray::append(SkPDFUnion&& value) { fValues.emplace_back(std::move(value)); }
void SkPDFArray::appendInt(int32_t value) { this->append(SkPDFUnion::Int(value)); }
void SkPDFArray::appendColorComponent(uint8_t value) {
    this->append(SkPDFUnion::ColorComponent(value));
}
void SkPDFArray::appendColorComponentF(float value) {
    this->append(SkPDFUnion::ColorComponentF(value));
}
void SkPDFArray::appendBool(bool value) { this->append(SkPDFUnion::Bool(value)); }
void SkPDFArray::appendScalar(SkScalar value) { this->append(SkPDFUnion::Scalar(value)); }
void SkPDFArray::appendName(const char name[]) { this->append(SkPDFUnion::Name(SkString(name))); }
void SkPDFArray::appendName(SkString name) { this->append(SkPDFUnion::Name(std::move(name))); }
void SkPDFArray::appendByteString(SkString value) {
    this->append(SkPDFUnion::ByteString(std::move(value)));
}
void SkPDFArray::appendTextString(SkString value) {
    this->append(SkPDFUnion::TextString(std::move(value)));
}
void SkPDFArray::appendByteString(const char value[]) {
    this->append(SkPDFUnion::ByteString(value));
}
void SkPDFArray::appendTextString(const char value[]) {
    this->append(SkPDFUnion::TextString(value));
}
void SkPDFArray::appendObject(std::unique_ptr<SkPDFObject>&& objSp) {
    this->append(SkPDFUnion::Object(std::move(objSp)));
}
void SkPDFArray::appendRef(SkPDFIndirectReference ref) { this->append(SkPDFUnion::Ref(ref)); }

SkPDFDict::~SkPDFDict() {}

SkPDFDict::SkPDFDict(const char type[]) {
    if (type) {
        this->insertName("Type", type);
    }
}

void SkPDFDict::emitObject(SkWStream* stream) const {
    stream->writeText("<<");
    for (size_t i = 0; i < fRecords.size(); ++i) {
        const std::pair<SkPDFUnion, SkPDFUnion>& record = fRecords[i];
        record.first.emitObject(stream);
        stream->writeText(" ");
        record.second.emitObject(stream);
        if (i + 1 < fRecords.size()) {
            stream->writeText("\n");
        }
    }
    stream->writeText(">>");
}

size_t SkPDFDict::size() const { return fRecords.size(); }
void SkPDFDict::reserve(int n) { fRecords.reserve(n); }
void SkPDFDict::insertRef(const char key[], SkPDFIndirectReference ref) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Ref(ref));
}
void SkPDFDict::insertRef(SkString key, SkPDFIndirectReference ref) {
    fRecords.emplace_back(SkPDFUnion::Name(std::move(key)), SkPDFUnion::Ref(ref));
}
void SkPDFDict::insertObject(const char key[], std::unique_ptr<SkPDFObject>&& objSp) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Object(std::move(objSp)));
}
void SkPDFDict::insertObject(SkString key, std::unique_ptr<SkPDFObject>&& objSp) {
    fRecords.emplace_back(SkPDFUnion::Name(std::move(key)), SkPDFUnion::Object(std::move(objSp)));
}
void SkPDFDict::insertBool(const char key[], bool value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Bool(value));
}
void SkPDFDict::insertInt(const char key[], int32_t value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Int(value));
}
void SkPDFDict::insertInt(const char key[], size_t value) {
    this->insertInt(key, SkToS32(value));
}
void SkPDFDict::insertColorComponentF(const char key[], SkScalar value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::ColorComponentF(value));
}
void SkPDFDict::insertScalar(const char key[], SkScalar value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Scalar(value));
}
void SkPDFDict::insertName(const char key[], const char name[]) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Name(name));
}
void SkPDFDict::insertName(const char key[], SkString name) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::Name(std::move(name)));
}
void SkPDFDict::insertByteString(const char key[], const char value[]) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::ByteString(value));
}
void SkPDFDict::insertTextString(const char key[], const char value[]) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::TextString(value));
}
void SkPDFDict::insertByteString(const char key[], SkString value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::ByteString(std::move(value)));
}
void SkPDFDict::insertTextString(const char key[], SkString value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), SkPDFUnion::TextString(std::move(value)));
}
void SkPDFDict::insertUnion(const char key[], SkPDFUnion&& value) {
    fRecords.emplace_back(SkPDFUnion::Name(key), std::move(value));
}

static void serialize_stream(SkPDFDict* origDict,
                             SkStreamAsset* stream,
                             SkPDFSteamCompressionEnabled compress,
                             SkPDFDocument* doc,
                             SkPDFIndirectReference ref) {
    SkASSERT(stream && stream->hasLength());

    std::unique_ptr<SkStreamAsset> tmp;
    SkPDFDict tmpDict;
    SkPDFDict& dict = origDict ? *origDict : tmpDict;
    int32_t level = SkToInt(doc->metadata().fCompressionLevel);
    if (skia_rs_pdf_should_compress_stream(
                level, compress == SkPDFSteamCompressionEnabled::Yes, stream->getLength())) {
        SkDynamicMemoryWStream compressedData;
        SkDeflateWStream deflateWStream(&compressedData, level);
        SkStreamPriv::Copy(&deflateWStream, stream);
        deflateWStream.finalize();
        if (skia_rs_pdf_should_use_compressed(stream->getLength(), compressedData.bytesWritten())) {
            tmp = compressedData.detachAsStream();
            stream = tmp.get();
            dict.insertName("Filter", "FlateDecode");
        } else {
            SkAssertResult(stream->rewind());
        }
    }
    dict.insertInt("Length", stream->getLength());
    doc->emitStream(dict,
                    [stream](SkWStream* dst) { dst->writeStream(stream, stream->getLength()); },
                    ref);
}

SkPDFIndirectReference SkPDFStreamOut(std::unique_ptr<SkPDFDict> dict,
                                      std::unique_ptr<SkStreamAsset> content,
                                      SkPDFDocument* doc,
                                      SkPDFSteamCompressionEnabled compress) {
    SkPDFIndirectReference ref = doc->reserveRef();
    if (SkFunctionalExecutor* executor = doc->executor()) {
        SkPDFDict* dictPtr = dict.release();
        SkStreamAsset* contentPtr = content.release();
        doc->incrementJobCount();
        executor->add([dictPtr, contentPtr, compress, doc, ref]() {
            serialize_stream(dictPtr, contentPtr, compress, doc, ref);
            delete dictPtr;
            delete contentPtr;
            doc->signalJobComplete();
        });
        return ref;
    }
    serialize_stream(dict.get(), content.get(), compress, doc, ref);
    return ref;
}

// ============================================================================
// 5. SkPDFUtils (src/pdf/SkPDFUtils.cpp)
// ============================================================================

const char* SkPDFUtils::BlendModeName(SkBlendMode mode) {
    return skia_rs_pdf_blend_mode_name(static_cast<int32_t>(mode));
}

std::unique_ptr<SkPDFArray> SkPDFUtils::RectToArray(const SkRect& r) {
    return SkPDFMakeArray(r.left(), r.top(), r.right(), r.bottom());
}

std::unique_ptr<SkPDFArray> SkPDFUtils::MatrixToArray(const SkMatrix& matrix) {
    SkScalar a[6];
    if (!matrix.asAffine(a)) {
        SkMatrix::SetAffineIdentity(a);
    }
    return SkPDFMakeArray(a[0], a[1], a[2], a[3], a[4], a[5]);
}

void SkPDFUtils::MoveTo(SkScalar x, SkScalar y, SkWStream* content) {
    write_and_free_bytes(content, skia_rs_pdf_move_to(x, y));
}

void SkPDFUtils::AppendLine(SkScalar x, SkScalar y, SkWStream* content) {
    write_and_free_bytes(content, skia_rs_pdf_append_line(x, y));
}

void SkPDFUtils::AppendRectangle(const SkRect& rect, SkWStream* content) {
    write_and_free_bytes(
            content,
            skia_rs_pdf_append_rectangle(rect.fLeft, rect.fTop, rect.fRight, rect.fBottom));
}

bool SkPDFUtils::EmitPath(const SkPath& path,
                          EmptyPath emptyPath,
                          EmptyVerb emptyVerb,
                          EmptyArea emptyArea,
                          SkWStream* content,
                          SkScalar tolerance) {
    if (path.isEmpty()) {
        if (emptyPath == EmptyPath::Preserve) {
            SkPDFUtils::AppendRectangle({0, 0, 0, 0}, content);
            return true;
        }
        return false;
    }

    SkRect rect;
    bool isClosed;
    SkPathDirection direction;
    if (path.isRect(&rect, &isClosed, &direction) && isClosed &&
        (SkPathDirection::kCW == direction || SkPathFillType::kEvenOdd == path.getFillType())) {
        SkPDFUtils::AppendRectangle(rect, content);
        return true;
    }

    const bool preserveEmptyVerbs = emptyVerb == EmptyVerb::Preserve;
    const bool discardEmptyArea = emptyArea == EmptyArea::Discard;
    SkiaRsPdfContourBuffer* cb = skia_rs_pdf_contour_new(preserveEmptyVerbs, discardEmptyArea);

    SkPath::Iter iter(path, false);
    while (auto rec = iter.next()) {
        SkSpan<const SkPoint> args = rec->fPoints;
        switch (rec->fVerb) {
            case SkPathVerb::kMove:
                skia_rs_pdf_contour_move(cb, args[0].fX, args[0].fY);
                break;
            case SkPathVerb::kLine:
                skia_rs_pdf_contour_line(cb, args[0].fX, args[0].fY, args[1].fX, args[1].fY);
                break;
            case SkPathVerb::kQuad:
                skia_rs_pdf_contour_quad(
                        cb, args[0].fX, args[0].fY, args[1].fX, args[1].fY, args[2].fX, args[2].fY);
                break;
            case SkPathVerb::kConic:
                if (preserveEmptyVerbs || !SkPathPriv::AllPointsEq(args)) {
                    SkAutoConicToQuads converter;
                    const SkPoint* quads =
                            converter.computeQuads(args, rec->conicWeight(), tolerance);
                    for (int i = 0; i < converter.countQuads(); ++i) {
                        const SkPoint* q = &quads[i * 2];
                        skia_rs_pdf_contour_conic_quad(
                                cb, q[0].fX, q[0].fY, q[1].fX, q[1].fY, q[2].fX, q[2].fY);
                    }
                }
                break;
            case SkPathVerb::kCubic:
                skia_rs_pdf_contour_cubic(cb,
                                          args[0].fX, args[0].fY,
                                          args[1].fX, args[1].fY,
                                          args[2].fX, args[2].fY,
                                          args[3].fX, args[3].fY);
                break;
            case SkPathVerb::kClose:
                skia_rs_pdf_contour_close(cb);
                break;
        }
    }

    bool wroteContent = false;
    SkiaRsPdfBytes bytes = skia_rs_pdf_contour_finish(cb, &wroteContent);
    write_and_free_bytes(content, bytes);
    return wroteContent;
}

void SkPDFUtils::ClosePath(SkWStream* content) {
    write_and_free_bytes(content, skia_rs_pdf_close_path());
}

void SkPDFUtils::PaintPath(SkPaint::Style style, SkPathFillType fill, SkWStream* content) {
    if (style != SkPaint::kStroke_Style) {
        NOT_IMPLEMENTED(fill == SkPathFillType::kInverseEvenOdd, false);
        NOT_IMPLEMENTED(fill == SkPathFillType::kInverseWinding, false);
    }
    write_and_free_bytes(
            content,
            skia_rs_pdf_paint_path(static_cast<uint32_t>(style), static_cast<uint32_t>(fill)));
}

void SkPDFUtils::StrokePath(SkWStream* content) {
    SkPDFUtils::PaintPath(SkPaint::kStroke_Style, SkPathFillType::kWinding, content);
}

void SkPDFUtils::ApplyGraphicState(int objectIndex, SkWStream* content) {
    write_and_free_bytes(content, skia_rs_pdf_apply_graphic_state(objectIndex));
}

void SkPDFUtils::ApplyPattern(int objectIndex, SkWStream* content) {
    write_and_free_bytes(content, skia_rs_pdf_apply_pattern(objectIndex));
}

size_t SkPDFUtils::ColorToDecimalF(float value, char (&result)[kFloatColorDecimalCount + 2]) {
    return skia_rs_pdf_color_to_decimal_f(value, reinterpret_cast<uint8_t*>(result));
}

size_t SkPDFUtils::ColorToDecimal(uint8_t value, char result[5]) {
    return skia_rs_pdf_color_to_decimal(value, reinterpret_cast<uint8_t*>(result));
}

bool SkPDFUtils::InverseTransformBBox(const SkMatrix& matrix, SkRect* bbox) {
    if (auto inverse = matrix.invert()) {
        inverse->mapRect(bbox);
        return true;
    }
    return false;
}

void SkPDFUtils::PopulateTilingPatternDict(SkPDFDict* pattern,
                                           SkRect& bbox,
                                           bool tileX,
                                           bool tileY,
                                           std::unique_ptr<SkPDFDict> resources,
                                           const SkMatrix& matrix) {
    const int kTiling_PatternType = 1;
    const int kColoredTilingPattern_PaintType = 1;
    const int kConstantSpacing_TilingType = 1;

    pattern->insertName("Type", "Pattern");
    pattern->insertInt("PatternType", kTiling_PatternType);
    pattern->insertInt("PaintType", kColoredTilingPattern_PaintType);
    pattern->insertInt("TilingType", kConstantSpacing_TilingType);
    pattern->insertObject("BBox", SkPDFUtils::RectToArray(bbox));
    pattern->insertScalar("XStep", bbox.width() + (tileX ? 0 : 2));
    pattern->insertScalar("YStep", bbox.height() + (tileY ? 0 : 2));
    pattern->insertObject("Resources", std::move(resources));
    if (!matrix.isIdentity()) {
        pattern->insertObject("Matrix", SkPDFUtils::MatrixToArray(matrix));
    }
}

bool SkPDFUtils::ToBitmap(const SkImage* img, SkBitmap* dst) {
    SkASSERT(img);
    SkASSERT(dst);
    SkBitmap bitmap;
    if (as_IB(img)->getROPixels(nullptr, &bitmap)) {
        SkASSERT(bitmap.dimensions() == img->dimensions());
        SkASSERT(!bitmap.drawsNothing());
        *dst = std::move(bitmap);
        return true;
    }
    return false;
}

void SkPDFUtils::AppendTransform(const SkMatrix& matrix, SkWStream* content) {
    SkScalar values[6];
    if (!matrix.asAffine(values)) {
        SkMatrix::SetAffineIdentity(values);
    }
    write_and_free_bytes(content, skia_rs_pdf_append_transform(values));
}

#if defined(SK_BUILD_FOR_WIN)
void SkPDFUtils::GetDateTime(SkPDF::DateTime* dt) {
    if (dt) {
        SYSTEMTIME st;
        GetSystemTime(&st);
        dt->fTimeZoneMinutes = 0;
        dt->fYear = st.wYear;
        dt->fMonth = SkToU8(st.wMonth);
        dt->fDayOfWeek = SkToU8(st.wDayOfWeek);
        dt->fDay = SkToU8(st.wDay);
        dt->fHour = SkToU8(st.wHour);
        dt->fMinute = SkToU8(st.wMinute);
        dt->fSecond = SkToU8(st.wSecond);
    }
}
#else
void SkPDFUtils::GetDateTime(SkPDF::DateTime* dt) {
    if (dt) {
        time_t m_time;
        time(&m_time);
        struct tm tstruct;
        gmtime_r(&m_time, &tstruct);
        dt->fTimeZoneMinutes = 0;
        dt->fYear = tstruct.tm_year + 1900;
        dt->fMonth = SkToU8(tstruct.tm_mon + 1);
        dt->fDayOfWeek = SkToU8(tstruct.tm_wday);
        dt->fDay = SkToU8(tstruct.tm_mday);
        dt->fHour = SkToU8(tstruct.tm_hour);
        dt->fMinute = SkToU8(tstruct.tm_min);
        dt->fSecond = SkToU8(tstruct.tm_sec);
    }
}
#endif

// ============================================================================
// 6. SkPDFMetadata (src/pdf/SkPDFMetadata.cpp)
// ============================================================================

// Exported symbol matching SkPDFMetadata.cpp (non-static in upstream).
SkString escape_xml(const SkString& input,
                    const char* before = nullptr,
                    const char* after = nullptr) {
    return skstring_and_free_bytes(skia_rs_pdf_escape_xml(
            reinterpret_cast<const uint8_t*>(input.c_str()),
            input.size(),
            reinterpret_cast<const uint8_t*>(before),
            before ? strlen(before) : 0,
            reinterpret_cast<const uint8_t*>(after),
            after ? strlen(after) : 0));
}

namespace {
static const struct {
    const char* const key;
    SkString SkPDF::Metadata::*const valuePtr;
} gMetadataKeys[] = {
        {"Title", &SkPDF::Metadata::fTitle},
        {"Author", &SkPDF::Metadata::fAuthor},
        {"Subject", &SkPDF::Metadata::fSubject},
        {"Keywords", &SkPDF::Metadata::fKeywords},
        {"Creator", &SkPDF::Metadata::fCreator},
        {"Producer", &SkPDF::Metadata::fProducer},
};
}  // namespace

std::unique_ptr<SkPDFObject> SkPDFMetadata::MakeDocumentInformationDict(
        const SkPDF::Metadata& metadata) {
    auto dict = SkPDFMakeDict();
    for (const auto keyValuePtr : gMetadataKeys) {
        const SkString& value = metadata.*(keyValuePtr.valuePtr);
        if (value.size() > 0) {
            dict->insertTextString(keyValuePtr.key, value);
        }
    }
    SkiaRsPdfDateTime creation = to_ffi_date(metadata.fCreation);
    if (!skia_rs_pdf_date_is_zero(&creation)) {
        dict->insertTextString("CreationDate",
                               skstring_and_free_bytes(skia_rs_pdf_format_date(&creation)));
    }
    SkiaRsPdfDateTime modified = to_ffi_date(metadata.fModified);
    if (!skia_rs_pdf_date_is_zero(&modified)) {
        dict->insertTextString("ModDate",
                               skstring_and_free_bytes(skia_rs_pdf_format_date(&modified)));
    }
    return dict;
}

SkUUID SkPDFMetadata::CreateUUID(const SkPDF::Metadata& metadata) {
    double msec = SkTime::GetMSecs();
    SkPDF::DateTime nowDt;
    SkPDFUtils::GetDateTime(&nowDt);
    SkiaRsPdfDateTime nowFfi = to_ffi_date(nowDt);
    SkiaRsPdfMetadataFields fields = to_ffi_metadata(metadata);
    SkUUID uuid;
    skia_rs_pdf_create_uuid(&fields, msec, &nowFfi, uuid.fData);
    return uuid;
}

std::unique_ptr<SkPDFObject> SkPDFMetadata::MakePdfId(const SkUUID& doc, const SkUUID& instance) {
    auto array = SkPDFMakeArray();
    static_assert(sizeof(SkUUID) == 16, "uuid_size");
    array->appendByteString(SkString(reinterpret_cast<const char*>(&doc), sizeof(SkUUID)));
    array->appendByteString(SkString(reinterpret_cast<const char*>(&instance), sizeof(SkUUID)));
    return array;
}

SkPDFIndirectReference SkPDFMetadata::MakeXMPObject(const SkPDF::Metadata& metadata,
                                                    const SkUUID& doc,
                                                    const SkUUID& instance,
                                                    SkPDFDocument* docPtr) {
    SkiaRsPdfMetadataFields fields = to_ffi_metadata(metadata);
    SkiaRsPdfBytes xml = skia_rs_pdf_make_xmp_xml(&fields, doc.fData, instance.fData);
    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict("Metadata");
    dict->insertName("Subtype", "XML");
    auto stream = SkMemoryStream::MakeCopy(xml.ptr, xml.len);
    skia_rs_pdf_bytes_free(xml);
    return SkPDFStreamOut(
            std::move(dict), std::move(stream), docPtr, SkPDFSteamCompressionEnabled::No);
}

// ============================================================================
// 7. SkPDFResourceDict (src/pdf/SkPDFResourceDict.cpp)
// ============================================================================

void SkPDFWriteResourceName(SkWStream* dst, SkPDFResourceType type, int key) {
    write_and_free_bytes(dst, skia_rs_pdf_write_resource_name(static_cast<uint32_t>(type), key));
}

static void add_resource_subdict(const std::vector<SkPDFIndirectReference>& resourceList,
                                 SkPDFResourceType type,
                                 SkPDFDict* dst) {
    if (!resourceList.empty()) {
        auto resources = SkPDFMakeDict();
        uint32_t ty = static_cast<uint32_t>(type);
        for (SkPDFIndirectReference ref : resourceList) {
            resources->insertRef(
                    skstring_and_free_bytes(skia_rs_pdf_format_resource_name(ty, ref.fValue)),
                    ref);
        }
        dst->insertObject(skia_rs_pdf_resource_type_dict_key(ty), std::move(resources));
    }
}

std::unique_ptr<SkPDFDict> SkPDFMakeResourceDict(
        const std::vector<SkPDFIndirectReference>& graphicStateResources,
        const std::vector<SkPDFIndirectReference>& shaderResources,
        const std::vector<SkPDFIndirectReference>& xObjectResources,
        const std::vector<SkPDFIndirectReference>& fontResources) {
    auto dict = SkPDFMakeDict();
    auto procSets = SkPDFMakeArray();
    static const char kProcs[][7] = {"PDF", "Text", "ImageB", "ImageC", "ImageI"};
    procSets->reserve(std::size(kProcs));
    for (const char* proc : kProcs) {
        procSets->appendName(proc);
    }
    dict->insertObject("ProcSet", std::move(procSets));
    add_resource_subdict(graphicStateResources, SkPDFResourceType::kExtGState, dict.get());
    add_resource_subdict(shaderResources, SkPDFResourceType::kPattern, dict.get());
    add_resource_subdict(xObjectResources, SkPDFResourceType::kXObject, dict.get());
    add_resource_subdict(fontResources, SkPDFResourceType::kFont, dict.get());
    return dict;
}

// ============================================================================
// 8. SkPDFTag (src/pdf/SkPDFTag.cpp)
// ============================================================================

struct SkPDFStructElem {
    SkiaRsPdfStructTree* fRustTree = nullptr;
    size_t fElemIdx = 0;
    size_t fParentIdx = 0;
    bool fHasParent = false;
    bool fOwnsRustTree = false;
    std::unique_ptr<SkPDFArray> fAttributes;
    // Only populated on the root SkPDFStructElem for O(1) lookup by elem_idx:
    std::vector<SkPDFStructElem*> fElemsByIdx;

    ~SkPDFStructElem() {
        if (fOwnsRustTree && fRustTree) {
            skia_rs_pdf_tag_tree_free(fRustTree);
            fRustTree = nullptr;
        }
    }
};

SkPDF::AttributeList::AttributeList() = default;
SkPDF::AttributeList::~AttributeList() = default;

void SkPDF::AttributeList::appendInt(const char* owner, const char* name, int value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    attrDict->insertInt(name, value);
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendFloat(const char* owner, const char* name, float value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    attrDict->insertScalar(name, value);
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendName(const char* owner, const char* name, const char* value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    attrDict->insertName(name, value);
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendTextString(const char* owner,
                                            const char* name,
                                            const char* value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    attrDict->insertTextString(name, value);
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendTextString(const char* owner, const char* name, SkString value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    attrDict->insertTextString(name, std::move(value));
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendFloatArray(const char* owner,
                                            const char* name,
                                            SkSpan<const float> value) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    std::unique_ptr<SkPDFArray> pdfArray = SkPDFMakeArray();
    for (float element : value) {
        pdfArray->appendScalar(element);
    }
    attrDict->insertObject(name, std::move(pdfArray));
    fAttrs->appendObject(std::move(attrDict));
}

void SkPDF::AttributeList::appendNodeIdArray(const char* owner,
                                             const char* name,
                                             SkSpan<const int> elemIds) {
    if (!fAttrs) {
        fAttrs = SkPDFMakeArray();
    }
    fElemIds.insert(fElemIds.end(), elemIds.begin(), elemIds.end());
    std::unique_ptr<SkPDFDict> attrDict = SkPDFMakeDict();
    attrDict->insertName("O", owner);
    std::unique_ptr<SkPDFArray> pdfArray = SkPDFMakeArray();
    for (int elemId : elemIds) {
        pdfArray->appendByteString(
                skstring_and_free_bytes(skia_rs_pdf_tag_string_from_elem_id(elemId)));
    }
    attrDict->insertObject(name, std::move(pdfArray));
    fAttrs->appendObject(std::move(attrDict));
}

SkPDFStructTree::SkPDFStructTree(SkPDF::StructureElementNode* node,
                                 SkPDF::Metadata::Outline outline)
        : fArena(4 * sizeof(SkPDFStructElem)) {
    if (node) {
        fRoot = fArena.make<SkPDFStructElem>();
        fRoot->fRustTree = skia_rs_pdf_tag_tree_new(static_cast<int32_t>(outline));
        fRoot->fOwnsRustTree = true;
        fOutline = outline;
        this->move(*node, fRoot, false);
    }
}

SkPDFStructTree::~SkPDFStructTree() = default;

void SkPDFStructTree::move(SkPDF::StructureElementNode& node,
                           SkPDFStructElem* structElem,
                           bool wantTitle) {
    bool childWantTitle = false;
    size_t elemIdx = skia_rs_pdf_tag_tree_add_elem(
            fRoot->fRustTree,
            structElem->fHasParent,
            structElem->fParentIdx,
            node.fNodeId,
            reinterpret_cast<const uint8_t*>(node.fTypeString.c_str()),
            node.fTypeString.size(),
            reinterpret_cast<const uint8_t*>(node.fAlt.c_str()),
            node.fAlt.size(),
            reinterpret_cast<const uint8_t*>(node.fLang.c_str()),
            node.fLang.size(),
            node.fAttributes.fElemIds.empty() ? nullptr : node.fAttributes.fElemIds.data(),
            node.fAttributes.fElemIds.size(),
            wantTitle,
            &childWantTitle);

    structElem->fRustTree = fRoot->fRustTree;
    structElem->fElemIdx = elemIdx;
    structElem->fAttributes = std::move(node.fAttributes.fAttrs);
    node.fAttributes.fElemIds.clear();
    if (!node.fTypeString.isEmpty()) {
        node.fTypeString.reset();
    }
    node.fAlt.reset();
    node.fLang.reset();

    if (fRoot->fElemsByIdx.size() <= elemIdx) {
        fRoot->fElemsByIdx.resize(elemIdx + 1, nullptr);
    }
    fRoot->fElemsByIdx[elemIdx] = structElem;
    fStructElemForElemId.set(node.fNodeId, structElem);

    size_t childCount = node.fChildVector.size();
    if (childCount > 0) {
        SkPDFStructElem* children = fArena.makeArray<SkPDFStructElem>(childCount);
        for (size_t i = 0; i < childCount; ++i) {
            children[i].fHasParent = true;
            children[i].fParentIdx = elemIdx;
            this->move(*node.fChildVector[i], &children[i], childWantTitle);
        }
    }
}

int SkPDFStructTree::Mark::elemId() const {
    return fStructElem
                   ? skia_rs_pdf_tag_tree_mark_elem_id(fStructElem->fRustTree, fStructElem->fElemIdx)
                   : 0;
}

SkString SkPDFStructTree::Mark::structType() const {
    SkASSERT(bool(*this));
    return skstring_and_free_bytes(
            skia_rs_pdf_tag_tree_mark_struct_type(fStructElem->fRustTree, fStructElem->fElemIdx));
}

int SkPDFStructTree::Mark::mcid() const {
    return fStructElem ? skia_rs_pdf_tag_tree_mark_mcid(
                                 fStructElem->fRustTree, fStructElem->fElemIdx, fMarkIndex)
                       : -1;
}

void SkPDFStructTree::Mark::accumulate(SkPoint point) {
    SkASSERT(bool(*this));
    skia_rs_pdf_tag_tree_mark_accumulate(
            fStructElem->fRustTree, fStructElem->fElemIdx, fMarkIndex, point.x(), point.y());
}

auto SkPDFStructTree::createMarkForElemId(int elemId,
                                          unsigned pageIndex,
                                          SkPDFParentTreeKey& structParentsKey) -> Mark {
    if (!fRoot) {
        return Mark();
    }
    size_t elemIdx = 0;
    size_t markIdx = 0;
    int32_t key = structParentsKey.fValue;
    if (!skia_rs_pdf_tag_tree_create_mark(
                fRoot->fRustTree, elemId, pageIndex, &key, &elemIdx, &markIdx)) {
        return Mark();
    }
    structParentsKey.fValue = key;
    return Mark(fRoot->fElemsByIdx[elemIdx], markIdx);
}

void SkPDFStructTree::setContentStreamRefForStructParentsKey(
        SkPDFParentTreeKey structParentsKey, SkPDFIndirectReference contentStreamRef) {
    if (!fRoot) {
        return;
    }
    skia_rs_pdf_tag_tree_set_content_stream_ref(
            fRoot->fRustTree, structParentsKey.fValue, contentStreamRef.fValue);
}

SkPDFIndirectReference SkPDFStructTree::getContentStreamRefForStructParentsKey(
        SkPDFParentTreeKey structParentsKey) const {
    if (!fRoot) {
        return SkPDFIndirectReference();
    }
    return SkPDFIndirectReference{skia_rs_pdf_tag_tree_get_content_stream_ref(
            fRoot->fRustTree, structParentsKey.fValue)};
}

SkPDFParentTreeKey SkPDFStructTree::createStructParentKeyForElemId(
        int elemId, unsigned pageIndex, SkPDFIndirectReference contentItemRef) {
    if (!fRoot) {
        return SkPDFParentTreeKey();
    }
    int32_t key = skia_rs_pdf_tag_tree_create_struct_parent_key(
            fRoot->fRustTree, elemId, pageIndex, contentItemRef.fValue);
    return SkPDFParentTreeKey{key};
}

SkPDFIndirectReference SkPDFStructTree::getContentItemRefForStructParentKey(
        SkPDFParentTreeKey structParentKey) const {
    if (!fRoot) {
        return SkPDFIndirectReference();
    }
    return SkPDFIndirectReference{skia_rs_pdf_tag_tree_get_content_item_ref(
            fRoot->fRustTree, structParentKey.fValue)};
}

void SkPDFStructTree::addStructElemTitle(int elemId, SkSpan<const char> title) {
    if (!fRoot) {
        return;
    }
    skia_rs_pdf_tag_tree_add_title(fRoot->fRustTree,
                                   elemId,
                                   reinterpret_cast<const uint8_t*>(title.data()),
                                   title.size());
}

namespace {

struct TagEmitCtx {
    SkPDFDocument* doc;
    SkPDFStructElem* root;
};

int32_t tag_reserve_ref(void* rawCtx) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    return ctx->doc->reserveRef().fValue;
}

int32_t tag_emit_struct_elem(void* rawCtx, const SkiaRsPdfTagEmitElem* e) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    SkPDFDict dict("StructElem");
    dict.insertName("S",
                    SkString(reinterpret_cast<const char*>(e->struct_type_ptr),
                             e->struct_type_len));
    if (e->alt_len > 0) {
        dict.insertTextString("Alt",
                              SkString(reinterpret_cast<const char*>(e->alt_ptr), e->alt_len));
    }
    if (e->lang_len > 0) {
        dict.insertTextString("Lang",
                              SkString(reinterpret_cast<const char*>(e->lang_ptr), e->lang_len));
    }
    dict.insertRef("P", SkPDFIndirectReference{e->parent_ref});
    if (e->has_pg_page) {
        dict.insertRef("Pg", ctx->doc->getPage(e->pg_page_index));
    }

    std::unique_ptr<SkPDFArray> kids(new SkPDFOptionalArray());
    for (size_t i = 0; i < e->kids_len; ++i) {
        const SkiaRsPdfTagKid& k = e->kids_ptr[i];
        switch (k.kind) {
            case 0:  // ChildRef
                kids->appendRef(SkPDFIndirectReference{k.val_a});
                break;
            case 1:  // Mcid
                kids->appendInt(k.val_a);
                break;
            case 2: {  // Mcr
                std::unique_ptr<SkPDFDict> mcr = SkPDFMakeDict("MCR");
                if (k.has_page_index) {
                    mcr->insertRef("Pg", ctx->doc->getPage(k.page_index));
                }
                if (k.has_stm_ref) {
                    mcr->insertRef("Stm", SkPDFIndirectReference{k.val_b});
                }
                mcr->insertInt("MCID", k.val_a);
                kids->appendObject(std::move(mcr));
                break;
            }
            case 3: {  // Objr
                std::unique_ptr<SkPDFDict> objr = SkPDFMakeDict("OBJR");
                objr->insertRef("Obj", SkPDFIndirectReference{k.val_a});
                objr->insertRef("Pg", ctx->doc->getPage(k.page_index));
                kids->appendObject(std::move(objr));
                break;
            }
            default:
                SkASSERT(false);
                break;
        }
    }
    dict.insertObject("K", std::move(kids));

    if (e->elem_idx < ctx->root->fElemsByIdx.size()) {
        SkPDFStructElem* cppElem = ctx->root->fElemsByIdx[e->elem_idx];
        if (cppElem && cppElem->fAttributes) {
            dict.insertObject("A", std::move(cppElem->fAttributes));
        }
    }

    if (e->id_ptr && e->id_len > 0) {
        dict.insertByteString("ID", SkString(reinterpret_cast<const char*>(e->id_ptr), e->id_len));
    }

    return ctx->doc->emit(dict, SkPDFIndirectReference{e->self_ref}).fValue;
}

int32_t tag_emit_mcid_array(void* rawCtx, const int32_t* refs, size_t len) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    SkPDFArray arr;
    for (size_t i = 0; i < len; ++i) {
        arr.appendRef(SkPDFIndirectReference{refs[i]});
    }
    return ctx->doc->emit(arr).fValue;
}

int32_t tag_emit_parent_tree(void* rawCtx, const SkiaRsPdfParentTreePair* pairs, size_t len) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    SkPDFDict parentTree("ParentTree");
    auto parentTreeNums = SkPDFMakeArray();
    for (size_t i = 0; i < len; ++i) {
        parentTreeNums->appendInt(pairs[i].key);
        parentTreeNums->appendRef(SkPDFIndirectReference{pairs[i].ref_num});
    }
    parentTree.insertObject("Nums", std::move(parentTreeNums));
    return ctx->doc->emit(parentTree).fValue;
}

int32_t tag_emit_id_tree(void* rawCtx, const SkiaRsPdfIdTreePair* pairs, size_t len) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    SkPDFDict idTreeLeaf;
    auto limits = SkPDFMakeArray();
    limits->appendByteString(
            SkString(reinterpret_cast<const char*>(pairs[0].id_ptr), pairs[0].id_len));
    limits->appendByteString(SkString(reinterpret_cast<const char*>(pairs[len - 1].id_ptr),
                                      pairs[len - 1].id_len));
    idTreeLeaf.insertObject("Limits", std::move(limits));
    auto names = SkPDFMakeArray();
    for (size_t i = 0; i < len; ++i) {
        names->appendByteString(
                SkString(reinterpret_cast<const char*>(pairs[i].id_ptr), pairs[i].id_len));
        names->appendRef(SkPDFIndirectReference{pairs[i].ref_num});
    }
    idTreeLeaf.insertObject("Names", std::move(names));
    auto idTreeKids = SkPDFMakeArray();
    idTreeKids->appendRef(ctx->doc->emit(idTreeLeaf));

    SkPDFDict idTreeRoot;
    idTreeRoot.insertObject("Kids", std::move(idTreeKids));
    return ctx->doc->emit(idTreeRoot).fValue;
}

int32_t tag_emit_root(void* rawCtx,
                      int32_t root_ref,
                      int32_t root_elem_ref,
                      int32_t parent_tree_next_key,
                      int32_t parent_tree_ref,
                      bool has_id_tree,
                      int32_t id_tree_ref) {
    auto* ctx = static_cast<TagEmitCtx*>(rawCtx);
    SkPDFDict structTreeRoot("StructTreeRoot");
    structTreeRoot.insertRef("K", SkPDFIndirectReference{root_elem_ref});
    structTreeRoot.insertInt("ParentTreeNextKey", parent_tree_next_key);
    structTreeRoot.insertRef("ParentTree", SkPDFIndirectReference{parent_tree_ref});
    if (has_id_tree) {
        structTreeRoot.insertRef("IDTree", SkPDFIndirectReference{id_tree_ref});
    }
    return ctx->doc->emit(structTreeRoot, SkPDFIndirectReference{root_ref}).fValue;
}

int32_t outline_reserve_ref(void* rawCtx) {
    return static_cast<SkPDFDocument*>(rawCtx)->reserveRef().fValue;
}

void outline_emit_entry(void* rawCtx, const SkiaRsPdfOutlineEntry* e) {
    auto* doc = static_cast<SkPDFDocument*>(rawCtx);
    SkPDFDict entry;
    entry.insertTextString("Title",
                           SkString(reinterpret_cast<const char*>(e->title_ptr), e->title_len));
    if (e->has_dest) {
        auto destination = SkPDFMakeArray();
        destination->appendRef(doc->getPage(e->dest_page_index));
        destination->appendName("XYZ");
        destination->appendScalar(e->dest_x);
        destination->appendScalar(e->dest_y);
        destination->appendInt(0);
        entry.insertObject("Dest", std::move(destination));
    }
    if (e->se_before_parent) {
        if (e->has_se) {
            entry.insertRef("SE", SkPDFIndirectReference{e->se_ref});
        }
        entry.insertRef("Parent", SkPDFIndirectReference{e->parent_ref});
    } else {
        entry.insertRef("Parent", SkPDFIndirectReference{e->parent_ref});
        if (e->has_se) {
            entry.insertRef("SE", SkPDFIndirectReference{e->se_ref});
        }
    }
    if (e->has_prev) {
        entry.insertRef("Prev", SkPDFIndirectReference{e->prev_ref});
    }
    if (e->has_next) {
        entry.insertRef("Next", SkPDFIndirectReference{e->next_ref});
    }
    if (e->has_children) {
        entry.insertRef("First", SkPDFIndirectReference{e->first_ref});
        entry.insertRef("Last", SkPDFIndirectReference{e->last_ref});
        entry.insertInt("Count", e->count);
    }
    doc->emit(entry, SkPDFIndirectReference{e->self_ref});
}

int32_t outline_emit_root(void* rawCtx,
                          int32_t outline_ref,
                          int32_t first_ref,
                          int32_t last_ref,
                          size_t count) {
    auto* doc = static_cast<SkPDFDocument*>(rawCtx);
    SkPDFDict outline("Outlines");
    outline.insertRef("First", SkPDFIndirectReference{first_ref});
    outline.insertRef("Last", SkPDFIndirectReference{last_ref});
    outline.insertInt("Count", count);
    return doc->emit(outline, SkPDFIndirectReference{outline_ref}).fValue;
}

}  // namespace

SkPDFIndirectReference SkPDFStructTree::emitStructTreeRoot(SkPDFDocument* doc) const {
    if (!fRoot) {
        return SkPDFIndirectReference();
    }
    TagEmitCtx ctx{doc, fRoot.get()};
    SkiaRsPdfTagEmitCallbacks cbs{
            &tag_reserve_ref,
            &tag_emit_struct_elem,
            &tag_emit_mcid_array,
            &tag_emit_parent_tree,
            &tag_emit_id_tree,
            &tag_emit_root,
    };
    return SkPDFIndirectReference{skia_rs_pdf_tag_tree_emit_root(fRoot->fRustTree, &cbs, &ctx)};
}

SkPDFIndirectReference SkPDFStructTree::makeOutline(SkPDFDocument* doc) const {
    if (!fRoot) {
        return SkPDFIndirectReference();
    }
    SkiaRsPdfOutlineEmitCallbacks cbs{
            &outline_reserve_ref,
            &outline_emit_entry,
            &outline_emit_root,
    };
    return SkPDFIndirectReference{skia_rs_pdf_tag_tree_make_outline(fRoot->fRustTree, &cbs, doc)};
}

SkString SkPDFStructTree::getRootLanguage() {
    if (!fRoot) {
        return SkString();
    }
    return skstring_and_free_bytes(skia_rs_pdf_tag_tree_root_language(fRoot->fRustTree));
}

// ============================================================================
// 9. SkPDFMakeCIDGlyphWidthsArray (src/pdf/SkPDFMakeCIDGlyphWidthsArray.cpp)
// ============================================================================

namespace {

void cid_run_cb(void* ctx, uint16_t first_gid, uint16_t last_gid, float advance) {
    auto* result = static_cast<SkPDFArray*>(ctx);
    result->appendInt(first_gid);
    result->appendInt(last_gid);
    result->appendScalar(advance);
}

void cid_range_cb(void* ctx, uint16_t first_gid, const float* widths, size_t count) {
    auto* result = static_cast<SkPDFArray*>(ctx);
    result->appendInt(first_gid);
    auto advanceArray = SkPDFMakeArray();
    for (size_t i = 0; i < count; ++i) {
        advanceArray->appendScalar(widths[i]);
    }
    result->appendObject(std::move(advanceArray));
}

}  // namespace

std::unique_ptr<SkPDFArray> SkPDFMakeCIDGlyphWidthsArray(const SkPDFStrikeSpec& pdfStrikeSpec,
                                                         const SkPDFGlyphUse& subset,
                                                         int32_t* defaultAdvance) {
    uint16_t emSize = static_cast<uint16_t>(static_cast<int>(pdfStrikeSpec.fUnitsPerEM));
    SkBulkGlyphMetricsAndPaths paths{pdfStrikeSpec.fStrikeSpec};

    auto result = SkPDFMakeArray();

    std::vector<SkGlyphID> glyphIDs;
    subset.getSetValues([&](unsigned index) { glyphIDs.push_back(SkTo<SkGlyphID>(index)); });
    auto glyphs = paths.glyphs(SkSpan(glyphIDs));

    std::vector<uint16_t> gids;
    std::vector<float> rawAdvances;
    gids.reserve(glyphs.size());
    rawAdvances.reserve(glyphs.size());
    for (const SkGlyph* glyph : glyphs) {
        gids.push_back(glyph->getGlyphID());
        rawAdvances.push_back(glyph->advanceX());
    }

    skia_rs_pdf_compute_cid_widths(gids.empty() ? nullptr : gids.data(),
                                   rawAdvances.empty() ? nullptr : rawAdvances.data(),
                                   gids.size(),
                                   emSize,
                                   defaultAdvance,
                                   &cid_run_cb,
                                   &cid_range_cb,
                                   result.get());
    return result;
}

// ============================================================================
// 10. SkPDFMakeToUnicodeCmap (src/pdf/SkPDFMakeToUnicodeCmap.cpp)
// ============================================================================

namespace {

bool subset_has_cb(void* ctx, uint16_t gid) {
    return static_cast<const SkPDFGlyphUse*>(ctx)->has(gid);
}

std::vector<SkiaRsPdfUnicodeExEntry> collect_unicode_ex(
        const THashMap<SkGlyphID, SkString>& glyphToUnicodeEx) {
    std::vector<SkiaRsPdfUnicodeExEntry> entries;
    entries.reserve(glyphToUnicodeEx.count());
    glyphToUnicodeEx.foreach([&](const SkGlyphID& glyphId, const SkString& str) {
        entries.push_back(SkiaRsPdfUnicodeExEntry{
                glyphId,
                reinterpret_cast<const uint8_t*>(str.c_str()),
                str.size(),
        });
    });
    return entries;
}

}  // namespace

void SkPDFAppendCmapSections(const SkUnichar* glyphToUnicode,
                             const THashMap<SkGlyphID, SkString>& glyphToUnicodeEx,
                             const SkPDFGlyphUse* subset,
                             SkDynamicMemoryWStream* cmap,
                             bool multiByteGlyphs,
                             SkGlyphID firstGlyphID,
                             SkGlyphID lastGlyphID) {
    auto exEntries = collect_unicode_ex(glyphToUnicodeEx);
    size_t g2uLen = glyphToUnicode ? static_cast<size_t>(lastGlyphID) + 1 : 0;
    SkiaRsPdfBytes bytes = skia_rs_pdf_append_cmap_sections(
            glyphToUnicode,
            g2uLen,
            exEntries.empty() ? nullptr : exEntries.data(),
            exEntries.size(),
            subset ? &subset_has_cb : nullptr,
            const_cast<SkPDFGlyphUse*>(subset),
            multiByteGlyphs,
            firstGlyphID,
            lastGlyphID);
    write_and_free_bytes(cmap, bytes);
}

std::unique_ptr<SkStreamAsset> SkPDFMakeToUnicodeCmap(
        const SkUnichar* glyphToUnicode,
        const THashMap<SkGlyphID, SkString>& glyphToUnicodeEx,
        const SkPDFGlyphUse* subset,
        bool multiByteGlyphs,
        SkGlyphID firstGlyphID,
        SkGlyphID lastGlyphID) {
    auto exEntries = collect_unicode_ex(glyphToUnicodeEx);
    size_t g2uLen = glyphToUnicode ? static_cast<size_t>(lastGlyphID) + 1 : 0;
    SkiaRsPdfBytes bytes = skia_rs_pdf_make_tounicode_cmap(
            glyphToUnicode,
            g2uLen,
            exEntries.empty() ? nullptr : exEntries.data(),
            exEntries.size(),
            subset ? &subset_has_cb : nullptr,
            const_cast<SkPDFGlyphUse*>(subset),
            multiByteGlyphs,
            firstGlyphID,
            lastGlyphID);
    SkDynamicMemoryWStream cmap;
    write_and_free_bytes(&cmap, bytes);
    return cmap.detachAsStream();
}

// ============================================================================
// 11. SkPDFSubsetFont (src/pdf/SkPDFSubsetFont.cpp — calls third_party/harfbuzz)
// ============================================================================

#if defined(SK_PDF_USE_HARFBUZZ_SUBSET)

namespace {

using HBBlob = std::unique_ptr<hb_blob_t, SkFunctionObject<hb_blob_destroy>>;
using HBFace = std::unique_ptr<hb_face_t, SkFunctionObject<hb_face_destroy>>;
using HBSubsetInput =
        std::unique_ptr<hb_subset_input_t, SkFunctionObject<hb_subset_input_destroy>>;

#if HB_VERSION_ATLEAST(10, 0, 0)
unsigned int skhb_get_table_tags_func(const hb_face_t*,
                                      unsigned int start_offset,
                                      unsigned int* table_count,
                                      hb_tag_t* table_tags,
                                      void* user_data) {
    SkTypeface& typeface = *reinterpret_cast<SkTypeface*>(user_data);
    int numTables = typeface.countTables();
    if (numTables <= 0 || static_cast<unsigned int>(numTables) <= start_offset) {
        *table_count = 0;
        return 0;
    }
    if (!table_count || *table_count == 0) {
        return numTables;
    }

    std::unique_ptr<SkFontTableTag[]> allTableTags = std::make_unique<SkFontTableTag[]>(numTables);
    int numTableTags = typeface.readTableTags({allTableTags.get(), numTables});
    if (numTableTags != numTables) {
        *table_count = 0;
        return 0;
    }

    static_assert(sizeof(*table_tags) == sizeof(allTableTags[0]), "");
    *table_count = std::min(*table_count, static_cast<unsigned int>(numTableTags) - start_offset);
    memcpy(table_tags, allTableTags.get() + start_offset, *table_count * sizeof(*table_tags));
    return numTableTags;
}
#endif

hb_blob_t* skhb_get_table(hb_face_t*, hb_tag_t tag, void* user_data) {
    SkTypeface& typeface = *reinterpret_cast<SkTypeface*>(user_data);
    auto data = typeface.copyTableData(tag);
    if (!data) {
        return nullptr;
    }
    SkData* rawData = data.release();
    return hb_blob_create(reinterpret_cast<char*>(rawData->writable_data()),
                          rawData->size(),
                          HB_MEMORY_MODE_READONLY,
                          rawData,
                          [](void* p) { SkSafeUnref(((SkData*)p)); });
}

HBBlob stream_to_blob(std::unique_ptr<SkStreamAsset> asset) {
    size_t size = asset->getLength();
    HBBlob blob;
    if (const void* base = asset->getMemoryBase()) {
        blob.reset(hb_blob_create(const_cast<char*>(static_cast<const char*>(base)),
                                  SkToUInt(size),
                                  HB_MEMORY_MODE_READONLY,
                                  asset.release(),
                                  [](void* p) { delete (SkStreamAsset*)p; }));
    } else {
        void* ptr = size ? sk_malloc_throw(size) : nullptr;
        asset->read(ptr, size);
        blob.reset(
                hb_blob_create((char*)ptr, SkToUInt(size), HB_MEMORY_MODE_READONLY, ptr, sk_free));
    }
    SkASSERT(blob);
    hb_blob_make_immutable(blob.get());
    return blob;
}

HBFace stream_to_face(std::unique_ptr<SkStreamAsset> asset, int index) {
    HBFace face;
    HBBlob blob(stream_to_blob(std::move(asset)));
    unsigned int num_hb_faces = hb_face_count(blob.get());
    if (0 < num_hb_faces && (unsigned)index < num_hb_faces) {
        face.reset(hb_face_create(blob.get(), (unsigned)index));
        if (face && hb_face_get_glyph_count(face.get()) == 0) {
            face.reset();
        }
    }
    return face;
}

sk_sp<SkData> to_data(HBBlob blob) {
    if (!blob) {
        return nullptr;
    }
    unsigned int length;
    const char* data = hb_blob_get_data(blob.get(), &length);
    if (!data || !length) {
        return nullptr;
    }
    return SkData::MakeWithProc(
            data,
            SkToSizeT(length),
            [](const void*, void* ctx) { hb_blob_destroy((hb_blob_t*)ctx); },
            blob.release());
}

HBFace make_subset(hb_subset_input_t* input, hb_face_t* face, bool retainZeroGlyph) {
    unsigned int flags = skia_rs_pdf_harfbuzz_subset_flags(retainZeroGlyph);
    hb_subset_input_set_flags(input, flags);
    return HBFace(hb_subset_or_fail(face, input));
}

}  // namespace

sk_sp<SkData> SkPDFSubsetFont(const SkTypeface& typeface, const SkPDFGlyphUse& glyphUsage) {
    HBFace face;
    if (!SkPDFCanSubsetTableBasedFonts()) {
        int index = 0;
        std::unique_ptr<SkStreamAsset> typefaceAsset = typeface.openStream(&index);
        if (typefaceAsset) {
            face = stream_to_face(std::move(typefaceAsset), index);
        }
    } else {
        int index = 0;
        std::unique_ptr<SkStreamAsset> typefaceAsset = typeface.openExistingStream(&index);
        if (typefaceAsset && typefaceAsset->getMemoryBase()) {
            face = stream_to_face(std::move(typefaceAsset), index);
        }
        if (!face) {
            face.reset(hb_face_create_for_tables(
                    skhb_get_table,
                    const_cast<SkTypeface*>(SkRef(&typeface)),
                    [](void* user_data) { SkSafeUnref(reinterpret_cast<SkTypeface*>(user_data)); }));
            hb_face_set_index(face.get(), (unsigned)index);
#if HB_VERSION_ATLEAST(10, 0, 0)
            hb_face_set_get_table_tags_func(
                    face.get(),
                    skhb_get_table_tags_func,
                    const_cast<SkTypeface*>(SkRef(&typeface)),
                    [](void* user_data) { SkSafeUnref(reinterpret_cast<SkTypeface*>(user_data)); });
#endif
            if (face && hb_face_get_glyph_count(face.get()) == 0) {
                face.reset();
            }
        }
    }

    HBSubsetInput input(hb_subset_input_create_or_fail());
    SkASSERT(input);
    if (!face || !input) {
        return nullptr;
    }
    hb_set_t* glyphs = hb_subset_input_glyph_set(input.get());
    glyphUsage.getSetValues([&glyphs](unsigned gid) { hb_set_add(glyphs, gid); });

    HBFace subset = make_subset(input.get(), face.get(), glyphUsage.has(0));
    if (!subset) {
        return nullptr;
    }

    HBBlob result(hb_face_reference_blob(subset.get()));
    return to_data(std::move(result));
}

bool SkPDFCanSubsetTableBasedFonts() {
    unsigned int major = 0, minor = 0, micro = 0;
    hb_version(&major, &minor, &micro);
    return skia_rs_pdf_can_subset_table_based_version(major, minor, micro);
}

#else

sk_sp<SkData> SkPDFSubsetFont(const SkTypeface&, const SkPDFGlyphUse&) { return nullptr; }
bool SkPDFCanSubsetTableBasedFonts() { return false; }

#endif  // defined(SK_PDF_USE_HARFBUZZ_SUBSET)

// ============================================================================
// 12. SkPDFType1Font (src/pdf/SkPDFType1Font.cpp)
// ============================================================================

namespace {

sk_sp<SkData> convert_type1_font_stream(std::unique_ptr<SkStreamAsset> srcStream,
                                        size_t* headerLen,
                                        size_t* dataLen,
                                        size_t* trailerLen) {
    size_t srcLen = srcStream ? srcStream->getLength() : 0;
    if (!srcLen) {
        return nullptr;
    }
    AutoTMalloc<uint8_t> sourceBuffer(SkToInt(srcLen));
    (void)srcStream->read(sourceBuffer.get(), srcLen);

    SkiaRsPdfType1Converted conv =
            skia_rs_pdf_convert_type1_font_stream(sourceBuffer.get(), srcLen);
    if (!conv.ok) {
        skia_rs_pdf_bytes_free(conv.data);
        return nullptr;
    }
    *headerLen = conv.header_len;
    *dataLen = conv.data_len;
    *trailerLen = conv.trailer_len;
    sk_sp<SkData> result = SkData::MakeWithCopy(conv.data.ptr, conv.data.len);
    skia_rs_pdf_bytes_free(conv.data);
    return result;
}

SkPDFIndirectReference make_type1_font_descriptor(SkPDFDocument* doc,
                                                  const SkPDFStrikeSpec& pdfStrikeSpec,
                                                  const SkAdvancedTypefaceMetrics* info) {
    SkPDFDict descriptor("FontDescriptor");
    uint16_t emSize = SkToU16(SkScalarRoundToInt(pdfStrikeSpec.fUnitsPerEM));
    if (info) {
        SkPDFFont::PopulateCommonFontDescriptor(&descriptor, *info, emSize, 0);
        if (skia_rs_pdf_font_can_embed(static_cast<uint8_t>(info->fFlags))) {
            int ttcIndex;
            size_t header = 0;
            size_t data = 0;
            size_t trailer = 0;
            const SkTypeface& typeface = pdfStrikeSpec.fStrikeSpec.typeface();
            std::unique_ptr<SkStreamAsset> rawFontData = typeface.openStream(&ttcIndex);
            sk_sp<SkData> fontData =
                    convert_type1_font_stream(std::move(rawFontData), &header, &data, &trailer);
            if (fontData) {
                std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
                dict->insertInt("Length1", header);
                dict->insertInt("Length2", data);
                dict->insertInt("Length3", trailer);
                auto fontStream = SkMemoryStream::Make(std::move(fontData));
                descriptor.insertRef("FontFile",
                                     SkPDFStreamOut(std::move(dict),
                                                    std::move(fontStream),
                                                    doc,
                                                    SkPDFSteamCompressionEnabled::Yes));
            }
        }
    }
    return doc->emit(descriptor);
}

const std::vector<SkString>& type_1_glyphnames(SkPDFDocument* canon, const SkTypeface& typeface) {
    SkTypefaceID typefaceID = typeface.uniqueID();
    const std::vector<SkString>* glyphNames = canon->fType1GlyphNames.find(typefaceID);
    if (!glyphNames) {
        std::vector<SkString> names(typeface.countGlyphs());
        SkPDFFont::GetType1GlyphNames(typeface, names.data());
        glyphNames = canon->fType1GlyphNames.set(typefaceID, std::move(names));
    }
    SkASSERT(glyphNames);
    return *glyphNames;
}

SkPDFIndirectReference type1_font_descriptor(SkPDFDocument* doc,
                                             const SkPDFStrikeSpec& pdfStrikeSpec) {
    const SkTypeface& typeface = pdfStrikeSpec.fStrikeSpec.typeface();
    SkTypefaceID typefaceID = typeface.uniqueID();
    if (SkPDFIndirectReference* ptr = doc->fFontDescriptors.find(typefaceID)) {
        return *ptr;
    }
    const SkAdvancedTypefaceMetrics* info = SkPDFFont::GetMetrics(typeface, doc);
    auto fontDescriptor = make_type1_font_descriptor(doc, pdfStrikeSpec, info);
    doc->fFontDescriptors.set(typefaceID, fontDescriptor);
    return fontDescriptor;
}

}  // namespace

void SkPDFEmitType1Font(const SkPDFFont& pdfFont, SkPDFDocument* doc) {
    const SkTypeface& typeface = pdfFont.strike().fPath.fStrikeSpec.typeface();
    const std::vector<SkString>& glyphNames = type_1_glyphnames(doc, typeface);
    SkGlyphID firstGlyphID = pdfFont.firstGlyphID();
    SkGlyphID lastGlyphID = pdfFont.lastGlyphID();

    SkPDFDict font("Font");
    font.insertRef("FontDescriptor", type1_font_descriptor(doc, pdfFont.strike().fPath));
    font.insertName("Subtype", "Type1");
    if (const SkAdvancedTypefaceMetrics* info = SkPDFFont::GetMetrics(typeface, doc)) {
        font.insertName("BaseFont", info->fPostScriptName);
    }

    unsigned glyphCount = 1 + lastGlyphID - firstGlyphID;
    SkASSERT(glyphCount > 0 && glyphCount <= 255);
    font.insertInt("FirstChar", (size_t)0);
    font.insertInt("LastChar", (size_t)glyphCount);
    {
        int emSize = pdfFont.strike().fPath.fUnitsPerEM;
        auto widths = SkPDFMakeArray();

        int glyphRangeSize = lastGlyphID - firstGlyphID + 2;
        AutoTArray<SkGlyphID> glyphIDs{glyphRangeSize};
        glyphIDs[0] = 0;
        for (unsigned gId = firstGlyphID; gId <= lastGlyphID; gId++) {
            glyphIDs[gId - firstGlyphID + 1] = gId;
        }
        SkBulkGlyphMetrics metrics{pdfFont.strike().fPath.fStrikeSpec};
        auto glyphs = metrics.glyphs(SkSpan(glyphIDs.get(), glyphRangeSize));
        for (int i = 0; i < glyphRangeSize; ++i) {
            widths->appendScalar(
                    skia_rs_pdf_from_font_units(glyphs[i]->advanceX(), SkToU16(emSize)));
        }
        font.insertObject("Widths", std::move(widths));
    }
    auto encDiffs = SkPDFMakeArray();
    encDiffs->reserve(lastGlyphID - firstGlyphID + 3);
    encDiffs->appendInt(0);

    SkASSERT(glyphNames.size() > lastGlyphID);
    const SkString unknown("UNKNOWN");
    encDiffs->appendName(glyphNames[0].isEmpty() ? unknown : glyphNames[0]);
    for (int gID = firstGlyphID; gID <= lastGlyphID; gID++) {
        encDiffs->appendName(glyphNames[gID].isEmpty() ? unknown : glyphNames[gID]);
    }

    auto encoding = SkPDFMakeDict("Encoding");
    encoding->insertObject("Differences", std::move(encDiffs));
    font.insertObject("Encoding", std::move(encoding));

    doc->emit(font, pdfFont.indirectReference());
}

// ============================================================================
// 13. SkPDFFont (src/pdf/SkPDFFont.cpp)
// ============================================================================

void SkPDFFont::GetType1GlyphNames(const SkTypeface& face, SkString* dst) {
    face.getPostScriptGlyphNames(dst);
}

namespace {

static const int32_t kPdfSymbolic = 4;

bool scale_paint(SkPaint& paint, SkScalar fontToEMScale) {
    if (SkMaskFilterBase* mfb = as_MFB(paint.getMaskFilter())) {
        SkMaskFilterBase::BlurRec blurRec;
        if (mfb->asABlur(&blurRec)) {
            blurRec.fSigma *= fontToEMScale;
            paint.setMaskFilter(SkMaskFilter::MakeBlur(blurRec.fStyle, blurRec.fSigma, true));
        } else {
            return false;
        }
    }
    if (SkPathEffectBase* peb = as_PEB(paint.getPathEffect())) {
        if (auto dashInfo = peb->asADash()) {
            SkSpan<const SkScalar> src = dashInfo->fIntervals;
            AutoSTArray<4, SkScalar> dst(src.size());
            for (size_t i = 0; i < src.size(); ++i) {
                dst[i] = src[i] * fontToEMScale;
            }
            paint.setPathEffect(SkDashPathEffect::Make(dst, dashInfo->fPhase * fontToEMScale));
        } else {
            return false;
        }
    }
    if (paint.getStyle() != SkPaint::kFill_Style && paint.getStrokeWidth() > 0) {
        paint.setStrokeWidth(paint.getStrokeWidth() * fontToEMScale);
    }
    return true;
}

}  // namespace

SkPDFStrikeSpec::SkPDFStrikeSpec(SkStrikeSpec strikeSpec, SkScalar em)
        : fStrikeSpec(std::move(strikeSpec)), fUnitsPerEM(em) {}

sk_sp<SkPDFStrike> SkPDFStrike::Make(SkPDFDocument* doc,
                                     const SkFont& font,
                                     const SkPaint& paint) {
#ifdef SK_PDF_BITMAP_GLYPH_RASTER_SIZE
    static constexpr float kBitmapFontSize = SK_PDF_BITMAP_GLYPH_RASTER_SIZE;
#else
    static constexpr float kBitmapFontSize = 64;
#endif

    SkScalar unitsPerEm = static_cast<SkScalar>(font.getTypeface()->getUnitsPerEm());
    int glyphCount = font.getTypeface()->countGlyphs();
    if (unitsPerEm <= 0 || glyphCount <= 0) {
        return nullptr;
    }

    SkFont canonFont(font);
    canonFont.setBaselineSnap(false);
    canonFont.setEdging(SkFont::Edging::kAntiAlias);
    canonFont.setEmbeddedBitmaps(false);
    canonFont.setForceAutoHinting(false);
    canonFont.setHinting(SkFontHinting::kNone);
    canonFont.setLinearMetrics(true);
    canonFont.setScaleX(1.0f);
    canonFont.setSkewX(0.0f);
    canonFont.setSubpixel(false);

    SkPaint pathPaint(paint);
    if (scale_paint(pathPaint, unitsPerEm / font.getSize())) {
        canonFont.setSize(unitsPerEm);
    } else {
        canonFont.setSize(font.getSize());
    }
    SkScalar pathStrikeEM = canonFont.getSize();
    SkStrikeSpec pathStrikeSpec =
            SkStrikeSpec::MakeWithNoDevice(canonFont, &pathPaint, SkScalerContextFlags::kNone);

    if (sk_sp<SkPDFStrike>* strike = doc->fStrikes.find(pathStrikeSpec.descriptor())) {
        return *strike;
    }

    if (kBitmapFontSize <= 0) {
        sk_sp<SkPDFStrike> strike(new SkPDFStrike(SkPDFStrikeSpec(pathStrikeSpec, pathStrikeEM),
                                                  SkPDFStrikeSpec(pathStrikeSpec, pathStrikeEM),
                                                  pathPaint.getMaskFilter(),
                                                  doc));
        doc->fStrikes.set(strike);
        return strike;
    }

    SkPaint imagePaint(paint);
    if (scale_paint(imagePaint, kBitmapFontSize / font.getSize())) {
        canonFont.setSize(kBitmapFontSize);
    } else {
        canonFont.setSize(font.getSize());
    }
    SkScalar imageStrikeEM = canonFont.getSize();
    SkStrikeSpec imageStrikeSpec =
            SkStrikeSpec::MakeWithNoDevice(canonFont, &imagePaint, SkScalerContextFlags::kNone);

    sk_sp<SkPDFStrike> strike(new SkPDFStrike(SkPDFStrikeSpec(pathStrikeSpec, pathStrikeEM),
                                              SkPDFStrikeSpec(imageStrikeSpec, imageStrikeEM),
                                              pathPaint.getMaskFilter(),
                                              doc));
    doc->fStrikes.set(strike);
    return strike;
}

SkPDFStrike::SkPDFStrike(SkPDFStrikeSpec path,
                         SkPDFStrikeSpec image,
                         bool hasMaskFilter,
                         SkPDFDocument* doc)
        : fPath(std::move(path)), fImage(std::move(image)), fHasMaskFilter(hasMaskFilter), fDoc(doc) {
    SkASSERT(fDoc);
}

const SkDescriptor& SkPDFStrike::Traits::GetKey(const sk_sp<SkPDFStrike>& strike) {
    return strike->fPath.fStrikeSpec.descriptor();
}

uint32_t SkPDFStrike::Traits::Hash(const SkDescriptor& descriptor) {
    return descriptor.getChecksum();
}

SkPDFFont::~SkPDFFont() = default;
SkPDFFont::SkPDFFont(SkPDFFont&&) = default;

const SkAdvancedTypefaceMetrics* SkPDFFont::GetMetrics(const SkTypeface& typeface,
                                                       SkPDFDocument* canon) {
    SkTypefaceID id = typeface.uniqueID();
    if (std::unique_ptr<SkAdvancedTypefaceMetrics>* ptr = canon->fTypefaceMetrics.find(id)) {
        return ptr->get();
    }

    int count = typeface.countGlyphs();
    if (count <= 0 || count > 1 + SkTo<int>(UINT16_MAX)) {
        canon->fTypefaceMetrics.set(id, nullptr);
        return nullptr;
    }

    std::unique_ptr<SkAdvancedTypefaceMetrics> metrics = typeface.getAdvancedMetrics();
    if (!metrics) {
        metrics = std::make_unique<SkAdvancedTypefaceMetrics>();
    }
    if (0 == metrics->fStemV || 0 == metrics->fCapHeight) {
        SkFont font;
        font.setHinting(SkFontHinting::kNone);
        font.setTypeface(sk_ref_sp(&typeface));
        font.setSize(1000);
        if (0 == metrics->fStemV) {
            int16_t stemV = SHRT_MAX;
            for (char c : {'i', 'I', '!', '1'}) {
                SkGlyphID g = font.unicharToGlyph(c);
                SkRect bounds;
                font.getBounds({&g, 1}, {&bounds, 1}, nullptr);
                stemV = std::min(stemV, SkToS16(SkScalarRoundToInt(bounds.width())));
            }
            metrics->fStemV = stemV;
        }
        if (0 == metrics->fCapHeight) {
            SkScalar capHeight = 0;
            for (char c : {'M', 'X'}) {
                SkGlyphID g = font.unicharToGlyph(c);
                SkRect bounds;
                font.getBounds({&g, 1}, {&bounds, 1}, nullptr);
                capHeight += bounds.height();
            }
            metrics->fCapHeight = SkToS16(SkScalarRoundToInt(capHeight / 2));
        }
    }
    metrics->fPostScriptName.prepend(canon->nextFontSubsetTag());
    return canon->fTypefaceMetrics.set(id, std::move(metrics))->get();
}

const std::vector<SkUnichar>& SkPDFFont::GetUnicodeMap(const SkTypeface& typeface,
                                                       SkPDFDocument* canon) {
    SkASSERT(canon);
    SkTypefaceID id = typeface.uniqueID();
    if (std::vector<SkUnichar>* ptr = canon->fToUnicodeMap.find(id)) {
        return *ptr;
    }
    std::vector<SkUnichar> buffer(typeface.countGlyphs());
    typeface.getGlyphToUnicodeMap(buffer);
    return *canon->fToUnicodeMap.set(id, std::move(buffer));
}

THashMap<SkGlyphID, SkString>& SkPDFFont::GetUnicodeMapEx(const SkTypeface& typeface,
                                                          SkPDFDocument* canon) {
    SkASSERT(canon);
    SkTypefaceID id = typeface.uniqueID();
    if (THashMap<SkGlyphID, SkString>* ptr = canon->fToUnicodeMapEx.find(id)) {
        return *ptr;
    }
    return *canon->fToUnicodeMapEx.set(id, THashMap<SkGlyphID, SkString>());
}

SkAdvancedTypefaceMetrics::FontType SkPDFFont::FontType(const SkPDFStrike& pdfStrike,
                                                        const SkAdvancedTypefaceMetrics& metrics) {
    uint8_t resolved = skia_rs_pdf_font_resolve_type(static_cast<uint8_t>(metrics.fFlags),
                                                     static_cast<uint8_t>(metrics.fType),
                                                     pdfStrike.fHasMaskFilter,
                                                     SkPDFCanSubsetTableBasedFonts());
    return static_cast<SkAdvancedTypefaceMetrics::FontType>(resolved);
}

SkPDFFont* SkPDFStrike::getFontResource(const SkGlyph* glyph) {
    const SkTypeface& typeface = fPath.fStrikeSpec.typeface();
    const SkAdvancedTypefaceMetrics* fontMetrics = SkPDFFont::GetMetrics(typeface, fDoc);
    SkASSERT(fontMetrics);
    const SkAdvancedTypefaceMetrics& metrics = *fontMetrics;

    SkAdvancedTypefaceMetrics::FontType baseType = SkPDFFont::FontType(*this, metrics);
    uint8_t effectiveType = 0;
    uint16_t subsetCode = 0;
    uint16_t firstNonZeroGlyph = 0;
    uint16_t lastGlyph = 0;
    skia_rs_pdf_font_compute_resource_range(static_cast<uint8_t>(baseType),
                                            glyph->isEmpty(),
                                            glyph->path() && !glyph->pathIsModified(),
                                            glyph->getGlyphID(),
                                            typeface.countGlyphs(),
                                            &effectiveType,
                                            &subsetCode,
                                            &firstNonZeroGlyph,
                                            &lastGlyph);

    auto type = static_cast<SkAdvancedTypefaceMetrics::FontType>(effectiveType);
    if (SkPDFFont* font = fFontMap.find(subsetCode)) {
        SkASSERT(SkPDFFont::IsMultiByte(type) == font->multiByteGlyphs());
        return font;
    }
    SkASSERT(glyph->getGlyphID() <= SkToU16(typeface.countGlyphs() - 1));
    auto ref = fDoc->reserveRef();
    return fFontMap.set(subsetCode, SkPDFFont(this, firstNonZeroGlyph, lastGlyph, type, ref));
}

SkPDFFont::SkPDFFont(const SkPDFStrike* strike,
                     SkGlyphID firstGlyphID,
                     SkGlyphID lastGlyphID,
                     SkAdvancedTypefaceMetrics::FontType fontType,
                     SkPDFIndirectReference indirectReference)
        : fStrike(strike)
        , fGlyphUsage(firstGlyphID, lastGlyphID)
        , fIndirectReference(indirectReference)
        , fFontType(fontType) {
    this->noteGlyphUsage(0);
}

void SkPDFFont::PopulateCommonFontDescriptor(SkPDFDict* descriptor,
                                             const SkAdvancedTypefaceMetrics& metrics,
                                             uint16_t emSize,
                                             int16_t defaultWidth) {
    SkiaRsPdfCommonFontDesc d = skia_rs_pdf_font_common_descriptor(
            static_cast<uint32_t>(metrics.fStyle),
            metrics.fAscent,
            metrics.fDescent,
            metrics.fStemV,
            metrics.fCapHeight,
            metrics.fItalicAngle,
            metrics.fBBox.left(),
            metrics.fBBox.top(),
            metrics.fBBox.right(),
            metrics.fBBox.bottom(),
            emSize,
            defaultWidth);
    descriptor->insertName("FontName", metrics.fPostScriptName);
    descriptor->insertInt("Flags", static_cast<size_t>(d.flags));
    descriptor->insertScalar("Ascent", d.ascent);
    descriptor->insertScalar("Descent", d.descent);
    descriptor->insertScalar("StemV", d.stem_v);
    descriptor->insertScalar("CapHeight", d.cap_height);
    descriptor->insertInt("ItalicAngle", d.italic_angle);
    descriptor->insertObject("FontBBox",
                             SkPDFMakeArray(d.bbox_left, d.bbox_bottom, d.bbox_right, d.bbox_top));
    if (d.has_missing_width) {
        descriptor->insertScalar("MissingWidth", d.missing_width);
    }
}

namespace {

void emit_subset_type0(const SkPDFFont& font, SkPDFDocument* doc) {
    const SkTypeface& typeface = font.strike().fPath.fStrikeSpec.typeface();
    const SkAdvancedTypefaceMetrics* metricsPtr = SkPDFFont::GetMetrics(typeface, doc);
    SkASSERT(metricsPtr);
    if (!metricsPtr) {
        return;
    }
    const SkAdvancedTypefaceMetrics& metrics = *metricsPtr;
    SkASSERT(skia_rs_pdf_font_can_embed(static_cast<uint8_t>(metrics.fFlags)));
    SkAdvancedTypefaceMetrics::FontType type = font.getType();

    auto descriptor = SkPDFMakeDict("FontDescriptor");
    uint16_t emSize = SkToU16(SkScalarRoundToInt(font.strike().fPath.fUnitsPerEM));
    SkPDFFont::PopulateCommonFontDescriptor(descriptor.get(), metrics, emSize, 0);

    int ttcIndex;
    std::unique_ptr<SkStreamAsset> fontAsset = typeface.openStream(&ttcIndex);
    size_t fontSize = fontAsset ? fontAsset->getLength() : 0;
    if (0 == fontSize) {
        SkDebugf("Error: (SkTypeface)(%p)::openStream() returned "
                 "empty stream (%p) when identified as kType1CID_Font "
                 "or kTrueType_Font.\n",
                 &typeface,
                 fontAsset.get());
    } else if (type == SkAdvancedTypefaceMetrics::kTrueType_Font) {
        sk_sp<SkData> subsetFontData;
        if (skia_rs_pdf_font_can_subset(static_cast<uint8_t>(metrics.fFlags))) {
            SkASSERT(font.firstGlyphID() == 1);
            subsetFontData = SkPDFSubsetFont(typeface, font.glyphUsage());
        }
        std::unique_ptr<SkStreamAsset> subsetFontAsset;
        if (subsetFontData) {
            subsetFontAsset = SkMemoryStream::Make(std::move(subsetFontData));
        } else {
            subsetFontAsset = std::move(fontAsset);
        }
        std::unique_ptr<SkPDFDict> streamDict = SkPDFMakeDict();
        streamDict->insertInt("Length1", subsetFontAsset->getLength());
        descriptor->insertRef("FontFile2",
                              SkPDFStreamOut(std::move(streamDict),
                                             std::move(subsetFontAsset),
                                             doc,
                                             SkPDFSteamCompressionEnabled::Yes));
    } else if (type == SkAdvancedTypefaceMetrics::kType1CID_Font) {
        std::unique_ptr<SkPDFDict> streamDict = SkPDFMakeDict();
        streamDict->insertName("Subtype", "CIDFontType0C");
        descriptor->insertRef("FontFile3",
                              SkPDFStreamOut(std::move(streamDict),
                                             std::move(fontAsset),
                                             doc,
                                             SkPDFSteamCompressionEnabled::Yes));
    } else {
        SkASSERT(false);
    }

    auto newCIDFont = SkPDFMakeDict("Font");
    newCIDFont->insertRef("FontDescriptor", doc->emit(*descriptor));
    newCIDFont->insertName("BaseFont", metrics.fPostScriptName);

    switch (type) {
        case SkAdvancedTypefaceMetrics::kType1CID_Font:
            newCIDFont->insertName("Subtype", "CIDFontType0");
            break;
        case SkAdvancedTypefaceMetrics::kTrueType_Font:
            newCIDFont->insertName("Subtype", "CIDFontType2");
            newCIDFont->insertName("CIDToGIDMap", "Identity");
            break;
        default:
            SkASSERT(false);
    }
    auto sysInfo = SkPDFMakeDict();
    sysInfo->insertByteString("Registry", "Adobe");
    sysInfo->insertByteString("Ordering", "Identity");
    sysInfo->insertInt("Supplement", 0);
    newCIDFont->insertObject("CIDSystemInfo", std::move(sysInfo));

    int32_t defaultWidth = 0;
    {
        std::unique_ptr<SkPDFArray> widths =
                SkPDFMakeCIDGlyphWidthsArray(font.strike().fPath, font.glyphUsage(), &defaultWidth);
        if (widths && widths->size() > 0) {
            newCIDFont->insertObject("W", std::move(widths));
        }
        newCIDFont->insertInt("DW", defaultWidth);
    }

    SkPDFDict fontDict("Font");
    fontDict.insertName("Subtype", "Type0");
    fontDict.insertName("BaseFont", metrics.fPostScriptName);
    fontDict.insertName("Encoding", "Identity-H");
    auto descendantFonts = SkPDFMakeArray();
    descendantFonts->appendRef(doc->emit(*newCIDFont));
    fontDict.insertObject("DescendantFonts", std::move(descendantFonts));

    const std::vector<SkUnichar>& glyphToUnicode = SkPDFFont::GetUnicodeMap(typeface, doc);
    SkASSERT(SkToSizeT(typeface.countGlyphs()) == glyphToUnicode.size());
    std::unique_ptr<SkStreamAsset> toUnicode =
            SkPDFMakeToUnicodeCmap(glyphToUnicode.data(),
                                   SkPDFFont::GetUnicodeMapEx(typeface, doc),
                                   &font.glyphUsage(),
                                   font.multiByteGlyphs(),
                                   font.firstGlyphID(),
                                   font.lastGlyphID());
    fontDict.insertRef("ToUnicode", SkPDFStreamOut(nullptr, std::move(toUnicode), doc));

    doc->emit(fontDict, font.indirectReference());
}

struct SingleByteGlyphIdIterator {
    SingleByteGlyphIdIterator(SkGlyphID first, SkGlyphID last) : fFirst(first), fLast(last) {
        SkASSERT(fFirst > 0);
        SkASSERT(fLast >= first);
    }
    struct Iter {
        void operator++() { fCurrent = (0 == fCurrent) ? fFirst : fCurrent + 1; }
        SkGlyphID operator*() const { return (SkGlyphID)fCurrent; }
        bool operator!=(const Iter& rhs) const { return fCurrent != rhs.fCurrent; }
        Iter(SkGlyphID f, int c) : fFirst(f), fCurrent(c) {}
    private:
        const SkGlyphID fFirst;
        int fCurrent;
    };
    Iter begin() const { return Iter(fFirst, 0); }
    Iter end() const { return Iter(fFirst, (int)fLast + 1); }
private:
    const SkGlyphID fFirst;
    const SkGlyphID fLast;
};

struct ImageAndOffset {
    sk_sp<SkImage> fImage;
    SkIPoint fOffset;
};

ImageAndOffset to_image(SkGlyphID gid, SkBulkGlyphMetricsAndImages* smallGlyphs) {
    const SkGlyph* glyph = smallGlyphs->glyph(SkPackedGlyphID{gid});
    SkMask mask = glyph->mask();
    if (!mask.fImage) {
        return {nullptr, {0, 0}};
    }
    SkIRect bounds = mask.fBounds;
    SkBitmap bm;
    switch (mask.fFormat) {
        case SkMask::kBW_Format: {
            const SkISize size = bounds.size();
            bm.allocPixels(SkImageInfo::Make(size, kGray_8_SkColorType, kUnknown_SkAlphaType));
            if (bm.width() > 0 && bm.height() > 0) {
                if (bm.rowBytes() == static_cast<size_t>(bm.width())) {
                    skia_rs_pdf_expand_bw_mask_to_gray8(mask.fImage,
                                                        bm.width(),
                                                        bm.height(),
                                                        mask.fRowBytes,
                                                        static_cast<uint8_t*>(bm.getPixels()));
                } else {
                    std::vector<uint8_t> tmp(static_cast<size_t>(bm.width()) * bm.height());
                    skia_rs_pdf_expand_bw_mask_to_gray8(
                            mask.fImage, bm.width(), bm.height(), mask.fRowBytes, tmp.data());
                    for (int y = 0; y < bm.height(); ++y) {
                        memcpy(bm.getAddr8(0, y),
                               tmp.data() + static_cast<size_t>(y) * bm.width(),
                               bm.width());
                    }
                }
            }
            bm.setImmutable();
            return {bm.asImage(), {bounds.x(), bounds.y()}};
        }
        case SkMask::kA8_Format:
        case SkMask::k3D_Format:
            return {SkImages::RasterFromData(
                            SkImageInfo::Make(
                                    bounds.size(), kGray_8_SkColorType, kUnknown_SkAlphaType),
                            SkData::MakeWithCopy(mask.fImage, mask.computeImageSize()),
                            mask.fRowBytes),
                    {bounds.x(), bounds.y()}};
        case SkMask::kARGB32_Format:
            return {SkImages::RasterFromData(
                            SkImageInfo::MakeN32Premul(bounds.size()),
                            SkData::MakeWithCopy(mask.fImage, mask.computeTotalImageSize()),
                            mask.fRowBytes),
                    {bounds.x(), bounds.y()}};
        case SkMask::kLCD16_Format:
        default:
            SkASSERT(false);
            return {nullptr, {0, 0}};
    }
}

SkPDFIndirectReference type3_descriptor(SkPDFDocument* doc,
                                        const SkTypeface& typeface,
                                        SkScalar xHeight) {
    if (SkPDFIndirectReference* ptr = doc->fType3FontDescriptors.find(typeface.uniqueID())) {
        return *ptr;
    }

    SkPDFDict descriptor("FontDescriptor");
    int32_t fontDescriptorFlags = kPdfSymbolic;

    SkString familyName;
    typeface.getFamilyName(&familyName);
    if (!familyName.isEmpty()) {
        descriptor.insertByteString("FontFamily", familyName);
    }

    descriptor.insertName("FontStretch",
                          skia_rs_pdf_type3_stretch_name(typeface.fontStyle().width()));
    descriptor.insertInt("FontWeight",
                         skia_rs_pdf_type3_font_weight(typeface.fontStyle().weight()));

    if (const SkAdvancedTypefaceMetrics* metrics = SkPDFFont::GetMetrics(typeface, doc)) {
        descriptor.insertName("FontName", metrics->fPostScriptName);
        descriptor.insertInt("ItalicAngle", metrics->fItalicAngle);
        fontDescriptorFlags |= (int32_t)metrics->fStyle;
        if (metrics->fCapHeight != 0) {
            descriptor.insertInt("CapHeight", metrics->fCapHeight);
        }
        if (metrics->fStemV != 0) {
            descriptor.insertInt("StemV", metrics->fStemV);
        }
        if (xHeight != 0) {
            descriptor.insertScalar("XHeight", xHeight);
        }
    }
    descriptor.insertInt("Flags", fontDescriptorFlags);
    SkPDFIndirectReference ref = doc->emit(descriptor);
    doc->fType3FontDescriptors.set(typeface.uniqueID(), ref);
    return ref;
}

void emit_subset_type3(const SkPDFFont& pdfFont, SkPDFDocument* doc) {
    const SkPDFStrike& pdfStrike = pdfFont.strike();
    SkGlyphID firstGlyphID = pdfFont.firstGlyphID();
    SkGlyphID lastGlyphID = pdfFont.lastGlyphID();
    const SkPDFGlyphUse& subset = pdfFont.glyphUsage();
    SkASSERT(lastGlyphID >= firstGlyphID);
    while (lastGlyphID > firstGlyphID && !subset.has(lastGlyphID)) {
        --lastGlyphID;
    }
    SkScalar emSize = pdfStrike.fPath.fUnitsPerEM;
    sk_sp<SkStrike> strike = pdfStrike.fPath.fStrikeSpec.findOrCreateStrike();
    SkASSERT(strike);
    SkScalar xHeight = strike->getFontMetrics().fXHeight;
    SkBulkGlyphMetricsAndPaths metricsAndPaths((sk_sp<SkStrike>(strike)));
    SkBulkGlyphMetricsAndDrawables metricsAndDrawables(std::move(strike));

    SkBulkGlyphMetricsAndImages smallGlyphs(pdfFont.strike().fImage.fStrikeSpec);
    float bitmapScale = emSize / pdfStrike.fImage.fUnitsPerEM;

    SkPDFDict font("Font");
    font.insertName("Subtype", "Type3");
    SkMatrix fontMatrix;
    fontMatrix.setScale(SkScalarInvert(emSize), -SkScalarInvert(emSize));
    font.insertObject("FontMatrix", SkPDFUtils::MatrixToArray(fontMatrix));

    auto charProcs = SkPDFMakeDict();
    auto encoding = SkPDFMakeDict("Encoding");

    auto encDiffs = SkPDFMakeArray();
    SkASSERT(firstGlyphID > 0);
    SkASSERT(lastGlyphID >= firstGlyphID);
    int glyphCount = lastGlyphID - firstGlyphID + 2;
    encDiffs->reserve(glyphCount + 1);
    encDiffs->appendInt(0);

    auto widthArray = SkPDFMakeArray();
    widthArray->reserve(glyphCount);

    SkIRect bbox = SkIRect::MakeEmpty();

    std::unique_ptr<SkPDFDict> xobjects = SkPDFMakeDict();
    std::unique_ptr<SkPDFDict> graphicStates = SkPDFMakeDict();
    for (SkGlyphID gID : SingleByteGlyphIdIterator(firstGlyphID, lastGlyphID)) {
        SkString characterName;
        SkScalar advance = 0.0f;

        if (gID != 0 && !subset.has(gID)) {
            characterName.set("g0");
            advance = 0.0f;
            encDiffs->appendName(std::move(characterName));
            widthArray->appendScalar(advance);
            continue;
        }

        const SkGlyph* pathGlyph = metricsAndPaths.glyph(gID);
        const SkGlyph* drawableGlyph = metricsAndDrawables.glyph(gID);

        characterName = skstring_and_free_bytes(skia_rs_pdf_type3_char_name(gID));
        advance = pathGlyph->advanceX();
        encDiffs->appendName(characterName);
        widthArray->appendScalar(advance);

        SkIRect glyphBBox = pathGlyph->iRect();
        bbox.join(glyphBBox);
        const SkPath* path = pathGlyph->path();
        SkDrawable* drawable = drawableGlyph->drawable();
        SkDynamicMemoryWStream content;
        if (drawable && !drawable->getBounds().isEmpty()) {
            sk_sp<SkPDFDevice> glyphDevice = sk_make_sp<SkPDFDevice>(glyphBBox.size(), doc);
            SkCanvas canvas(glyphDevice);
            canvas.translate(-glyphBBox.fLeft, -glyphBBox.fTop);
            canvas.drawDrawable(drawable);
            SkPDFIndirectReference xobject = SkPDFMakeFormXObject(
                    doc,
                    glyphDevice->content(),
                    SkPDFParentTreeKey(),
                    SkPDFMakeArray(0, 0, glyphBBox.width(), glyphBBox.height()),
                    glyphDevice->makeResourceDict(),
                    SkMatrix::Translate(glyphBBox.fLeft, glyphBBox.fTop),
                    nullptr);
            xobjects->insertRef(SkStringPrintf("Xg%X", gID), xobject);
            write_and_free_bytes(
                    &content,
                    skia_rs_pdf_format_type3_drawable_charproc(
                            drawableGlyph->advanceX(),
                            reinterpret_cast<const uint8_t*>(characterName.c_str()),
                            characterName.size()));
        } else if (path && !path->isEmpty() && !pdfStrike.fHasMaskFilter) {
            write_and_free_bytes(&content,
                                 skia_rs_pdf_format_glyph_width_and_bbox(pathGlyph->advanceX(),
                                                                         glyphBBox.fLeft,
                                                                         glyphBBox.fTop,
                                                                         glyphBBox.fRight,
                                                                         glyphBBox.fBottom));
            SkPaint::Style style =
                    pathGlyph->pathIsHairline() ? SkPaint::kStroke_Style : SkPaint::kFill_Style;
            using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
            const EmptyArea emptyArea =
                    style == SkPaint::kFill_Style ? EmptyArea::Discard : EmptyArea::Preserve;
            if (SkPDFUtils::EmitPath(
                        *path, EmptyPath::Discard, EmptyVerb::Discard, emptyArea, &content)) {
                SkPDFUtils::PaintPath(style, path->getFillType(), &content);
            }
        } else if (auto pimg = to_image(gID, &smallGlyphs); pimg.fImage) {
            if (pimg.fImage->colorType() != kGray_8_SkColorType) {
                write_and_free_bytes(
                        &content,
                        skia_rs_pdf_format_type3_color_bitmap_charproc(
                                pathGlyph->advanceX(),
                                pimg.fImage->width(),
                                pimg.fImage->height(),
                                pimg.fOffset.x(),
                                pimg.fOffset.y(),
                                bitmapScale,
                                reinterpret_cast<const uint8_t*>(characterName.c_str()),
                                characterName.size()));
                SkPDFIndirectReference image = SkPDFSerializeImage(pimg.fImage.get(), doc, 101);
                xobjects->insertRef(SkStringPrintf("Xg%X", gID), image);
            } else {
                const SkGlyph* smallGlyph = smallGlyphs.glyph(SkPackedGlyphID{gID});
                SkRect smallBBox = smallGlyph->rect();
                SkIRect smallIBox;
                SkMatrix::Scale(bitmapScale, bitmapScale).mapRect(smallBBox).roundOut(&smallIBox);
                bbox.join(smallIBox);

                if (pdfStrike.fHasMaskFilter) {
                    SkPDF::EncodeJpegCallback encodeJPEG = doc->metadata().jpegEncoder;
                    SkPDF::DecodeJpegCallback decodeJPEG = doc->metadata().jpegDecoder;
                    if (encodeJPEG && decodeJPEG) {
                        SkImage* image = pimg.fImage.get();
                        SkPixmap pm;
                        SkAssertResult(image->peekPixels(&pm));
                        SkDynamicMemoryWStream buffer;
                        if (encodeJPEG(&buffer, pm, SK_PDF_MASK_QUALITY)) {
                            std::unique_ptr<SkCodec> codec = decodeJPEG(buffer.detachAsData());
                            SkASSERT(codec);
                            sk_sp<SkImage> jpegImage = SkCodecs::DeferredImage(std::move(codec));
                            SkASSERT(jpegImage);
                            if (jpegImage) {
                                pimg.fImage = jpegImage;
                            }
                        }
                    }
                }

                const SkISize imageSize = pimg.fImage->dimensions();
                sk_sp<SkPDFDevice> glyphDevice = sk_sp(new SkPDFDevice(imageSize, doc));
                SkCanvas canvas(glyphDevice);
                canvas.drawImage(pimg.fImage, 0, 0);
                SkPDFIndirectReference sMask = SkPDFMakeFormXObject(
                        doc,
                        glyphDevice->content(),
                        SkPDFParentTreeKey(),
                        SkPDFMakeArray(0, 0, pimg.fImage->width(), pimg.fImage->height()),
                        glyphDevice->makeResourceDict(),
                        SkMatrix(),
                        "DeviceGray");

                SkPDFIndirectReference smaskGraphicState = SkPDFGraphicState::GetSMaskGraphicState(
                        sMask, false, SkPDFGraphicState::kLuminosity_SMaskMode, doc);

                write_and_free_bytes(
                        &content,
                        skia_rs_pdf_format_type3_gray_bitmap_charproc(pathGlyph->advanceX(),
                                                                      smallIBox.fLeft,
                                                                      smallIBox.fTop,
                                                                      smallIBox.fRight,
                                                                      smallIBox.fBottom,
                                                                      bitmapScale,
                                                                      pimg.fOffset.x(),
                                                                      pimg.fOffset.y(),
                                                                      smaskGraphicState.fValue,
                                                                      pimg.fImage->width(),
                                                                      pimg.fImage->height()));

                xobjects->insertRef(SkStringPrintf("Xg%X", gID), sMask);
                graphicStates->insertRef(SkStringPrintf("G%d", smaskGraphicState.fValue),
                                         smaskGraphicState);
            }
        } else {
            write_and_free_bytes(&content,
                                 skia_rs_pdf_format_glyph_width_and_bbox(pathGlyph->advanceX(),
                                                                         glyphBBox.fLeft,
                                                                         glyphBBox.fTop,
                                                                         glyphBBox.fRight,
                                                                         glyphBBox.fBottom));
        }
        charProcs->insertRef(std::move(characterName),
                             SkPDFStreamOut(nullptr, content.detachAsStream(), doc));
    }

    if (xobjects->size() || graphicStates->size()) {
        auto resources = SkPDFMakeDict();
        if (xobjects->size()) {
            resources->insertObject("XObject", std::move(xobjects));
        }
        if (graphicStates->size()) {
            resources->insertObject("ExtGState", std::move(graphicStates));
        }
        font.insertObject("Resources", std::move(resources));
    }

    encoding->insertObject("Differences", std::move(encDiffs));
    font.insertInt("FirstChar", 0);
    font.insertInt("LastChar", lastGlyphID - firstGlyphID + 1);
    font.insertObject("FontBBox",
                      SkPDFMakeArray(bbox.left(), bbox.bottom(), bbox.right(), bbox.top()));

    font.insertName("CIDToGIDMap", "Identity");

    const SkTypeface& pathTypeface = pdfStrike.fPath.fStrikeSpec.typeface();
    const std::vector<SkUnichar>& glyphToUnicode = SkPDFFont::GetUnicodeMap(pathTypeface, doc);
    SkASSERT(glyphToUnicode.size() == SkToSizeT(pathTypeface.countGlyphs()));
    auto toUnicodeCmap = SkPDFMakeToUnicodeCmap(glyphToUnicode.data(),
                                                SkPDFFont::GetUnicodeMapEx(pathTypeface, doc),
                                                &subset,
                                                false,
                                                firstGlyphID,
                                                lastGlyphID);
    font.insertRef("ToUnicode", SkPDFStreamOut(nullptr, std::move(toUnicodeCmap), doc));
    font.insertRef("FontDescriptor", type3_descriptor(doc, pathTypeface, xHeight));
    font.insertObject("Widths", std::move(widthArray));
    font.insertObject("Encoding", std::move(encoding));
    font.insertObject("CharProcs", std::move(charProcs));

    doc->emit(font, pdfFont.indirectReference());
}

}  // namespace

void SkPDFFont::emitSubset(SkPDFDocument* doc) const {
    switch (fFontType) {
        case SkAdvancedTypefaceMetrics::kType1CID_Font:
        case SkAdvancedTypefaceMetrics::kTrueType_Font:
            return emit_subset_type0(*this, doc);
#ifndef SK_PDF_DO_NOT_SUPPORT_TYPE_1_FONTS
        case SkAdvancedTypefaceMetrics::kType1_Font:
            return SkPDFEmitType1Font(*this, doc);
#endif
        default:
            return emit_subset_type3(*this, doc);
    }
}

bool SkPDFFont::CanEmbedTypeface(const SkTypeface& typeface, SkPDFDocument* doc) {
    const SkAdvancedTypefaceMetrics* metrics = SkPDFFont::GetMetrics(typeface, doc);
    return metrics && skia_rs_pdf_font_can_embed(static_cast<uint8_t>(metrics->fFlags));
}
