/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.11 (`modules/skparagraph/src/` layout files:
// Decorations.cpp, ParagraphBuilderImpl.cpp, ParagraphImpl.cpp,
// ParagraphPainterImpl.cpp, Run.cpp, TextLine.cpp, TextWrapper.cpp)
// delegating all layout, metrics, wrapping, justification, ellipsis, bidi,
// hit-testing, rect query, decoration, builder, and painter logic to safe Rust
// (`skia-rs-paragraph-layout` via `skia-rs-ffi/src/paragraph_layout.rs`).

#include "include/core/SkBlurTypes.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTextBlob.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkDiscretePathEffect.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skparagraph/include/DartTypes.h"
#include "modules/skparagraph/include/FontCollection.h"
#include "modules/skparagraph/include/Metrics.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/ParagraphBuilder.h"
#include "modules/skparagraph/include/ParagraphPainter.h"
#include "modules/skparagraph/include/ParagraphStyle.h"
#include "modules/skparagraph/include/TextShadow.h"
#include "modules/skparagraph/include/TextStyle.h"
#include "modules/skparagraph/src/Decorations.h"
#include "modules/skparagraph/src/OneLineShaper.h"
#include "modules/skparagraph/src/ParagraphBuilderImpl.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skparagraph/src/ParagraphPainterImpl.h"
#include "modules/skparagraph/src/Run.h"
#include "modules/skparagraph/src/TextLine.h"
#include "modules/skparagraph/src/TextWrapper.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#include "modules/skshaper/include/SkShaper_skunicode.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/core/SkFloatBits.h"
#include "src/core/SkStringUtils.h"
#include "src/core/SkTextBlobPriv.h"
#include "src/core/SkUTF.h"

#include <algorithm>
#include <array>
#include <cfloat>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <new>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// Rust FFI declarations (`skia-rs-ffi/src/paragraph_layout.rs`)
// ============================================================================

extern "C" {

struct SkiaRsParaLayoutRange {
    size_t start;
    size_t end;
};

struct SkiaRsParaLayoutPoint {
    float x;
    float y;
};

struct SkiaRsParaLayoutRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsParaLayoutLineMetrics {
    float ascent;
    float descent;
    float leading;
    float raw_ascent;
    float raw_descent;
    float raw_leading;
    bool force_strut;
};

struct SkiaRsParaLayoutTextBox {
    SkiaRsParaLayoutRect rect;
    uint8_t direction;
};

struct SkiaRsParaLayoutTextBoxBuf {
    SkiaRsParaLayoutTextBox* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaLayoutPosAffinity {
    int32_t position;
    uint8_t affinity;
};

struct SkiaRsParaLayoutUsizeBuf {
    size_t* ptr;
    size_t len;
    size_t cap;
};

void skia_rs_para_layout_free_usize_buf(SkiaRsParaLayoutUsizeBuf buf);
void skia_rs_para_layout_free_text_box_buf(SkiaRsParaLayoutTextBoxBuf buf);
int32_t skia_rs_para_layout_compare_round(float a, float b, bool apply_rounding_hack);

// Painter
struct SkiaRsParaLayoutPainterDecorParams {
    uint32_t color;
    float stroke_width;
    bool has_dash;
    float dash_intervals[4];
    bool anti_alias;
    bool is_stroke;
};

SkiaRsParaLayoutPainterDecorParams skia_rs_para_layout_painter_decor_params(
        uint32_t color, float stroke_width, bool has_dash, float on_length, float off_length);
bool skia_rs_para_layout_painter_shadow_needs_blur(float blur_sigma);
SkiaRsParaLayoutRect skia_rs_para_layout_painter_line_as_rect(
        float x, float y, float width, float stroke_width);

// Decorations
struct SkiaRsParaLayoutDecorMetrics {
    uint32_t flags;
    float x_height;
    float underline_thickness;
    float underline_position;
    float strikeout_thickness;
    float strikeout_position;
};

struct SkiaRsParaLayoutDecorPaint {
    uint32_t color;
    float stroke_width;
    bool has_dash;
    float dash_on;
    float dash_off;
};

struct SkiaRsParaLayoutWaveQuad {
    float dx1;
    float dy1;
    float dx2;
    float dy2;
};

struct SkiaRsParaLayoutWaveBuf {
    SkiaRsParaLayoutWaveQuad* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsParaLayoutGapSeg {
    float x0;
    float x1;
    float y;
};

struct SkiaRsParaLayoutGapResult {
    float initial_move_x;
    float y;
    SkiaRsParaLayoutGapSeg* segs_ptr;
    size_t segs_len;
    size_t segs_cap;
    bool has_trailing_move;
    float trailing_move_x;
};

struct SkiaRsParaLayoutDecorOp {
    uint8_t kind;
    float x;
    float y;
    float x1_or_width;
    float text_shift;
    SkiaRsParaLayoutRect rect1;
    bool has_rect2;
    SkiaRsParaLayoutRect rect2;
    float halo;
    SkiaRsParaLayoutDecorPaint paint;
};

struct SkiaRsParaLayoutDecorPlanResult {
    float thickness;
    float last_position;
    SkiaRsParaLayoutDecorOp* ops_ptr;
    size_t ops_len;
    size_t ops_cap;
};

float skia_rs_para_layout_decor_thickness(float font_size,
                                          SkiaRsParaLayoutDecorMetrics metrics,
                                          uint32_t dec_type,
                                          float thickness_multiplier);
float skia_rs_para_layout_decor_position(uint32_t decoration,
                                         float ascent,
                                         SkiaRsParaLayoutDecorMetrics metrics,
                                         float thickness);
SkiaRsParaLayoutDecorPaint skia_rs_para_layout_decor_paint(float font_size,
                                                           uint32_t dec_style,
                                                           uint32_t dec_color,
                                                           uint32_t text_color,
                                                           float thickness);
SkiaRsParaLayoutWaveBuf skia_rs_para_layout_decor_waves(float clip_width, float thickness);
void skia_rs_para_layout_free_wave_buf(SkiaRsParaLayoutWaveBuf buf);
void skia_rs_para_layout_decor_gap_bounds(SkiaRsParaLayoutRect rect,
                                          float baseline,
                                          float* out_bounds);
SkiaRsParaLayoutGapResult skia_rs_para_layout_decor_gaps(SkiaRsParaLayoutRect rect,
                                                         float halo,
                                                         const float* intersections_ptr,
                                                         size_t intersections_len);
void skia_rs_para_layout_free_gap_result(SkiaRsParaLayoutGapResult res);
SkiaRsParaLayoutDecorPlanResult skia_rs_para_layout_decor_plan(
        uint32_t dec_type,
        uint32_t dec_mode,
        uint32_t dec_style,
        uint32_t dec_color,
        uint32_t text_color,
        float thickness_multiplier,
        float font_size,
        SkiaRsParaLayoutDecorMetrics metrics,
        float run_correct_ascent,
        float run_ascent,
        float run_baseline_shift,
        SkiaRsParaLayoutRect clip,
        float text_shift);
void skia_rs_para_layout_free_decor_plan(SkiaRsParaLayoutDecorPlanResult res);

// Builder
struct SkiaRsParaLayoutPlaceholderPlan {
    bool call_end_run_if_needed;
    SkiaRsParaLayoutRange blocks_before;
    SkiaRsParaLayoutRange text_before;
    size_t placeholder_start;
    bool emit_placeholder_glyph;
};

bool skia_rs_para_layout_builder_push_needs_new_block(bool blocks_empty,
                                                      size_t last_block_end,
                                                      size_t utf8_len,
                                                      bool same_as_last_style);
uint8_t skia_rs_para_layout_builder_end_run_action(bool blocks_empty,
                                                   size_t last_block_start,
                                                   size_t utf8_len);
bool skia_rs_para_layout_builder_placeholder_needs_end_run(size_t utf8_len, bool last_one);
SkiaRsParaLayoutPlaceholderPlan skia_rs_para_layout_builder_plan_placeholder(
        size_t utf8_len,
        size_t blocks_len,
        bool has_prev_placeholder,
        size_t prev_blocks_before_end,
        size_t prev_range_end,
        bool last_one);
bool skia_rs_para_layout_builder_finalize_needs_end_run(size_t utf8_len);

// Run & Cluster
struct SkiaRsParaLayoutRunCorrectMetrics {
    float correct_ascent;
    float correct_descent;
    float correct_leading;
};

struct SkiaRsParaLayoutPlaceholderMetrics {
    float ascent;
    float descent;
    float leading;
    float correct_ascent;
    float correct_descent;
    float correct_leading;
};

struct SkiaRsParaLayoutLimitingClusters {
    bool found;
    size_t start;
    size_t end;
};

struct SkiaRsParaLayoutClusterFlags {
    bool is_whitespace_break;
    bool is_intra_word_break;
    bool is_hard_break;
    bool is_ideographic;
    bool is_soft_hyphen;
};

using SkiaRsParaLayoutMeasureUtf8Cb =
        float (*)(void* ctx, size_t run_index, size_t start, size_t len);

bool skia_rs_para_layout_run_has_nonzero_offsets(const SkiaRsParaLayoutPoint* offsets_ptr,
                                                 size_t len);
SkiaRsParaLayoutRunCorrectMetrics skia_rs_para_layout_run_calc_metrics(float ascent,
                                                                       float descent,
                                                                       float leading,
                                                                       float height_multiplier,
                                                                       float font_size,
                                                                       bool use_half_leading);
void skia_rs_para_layout_run_copy_positions(const SkiaRsParaLayoutPoint* positions_ptr,
                                            size_t positions_len,
                                            const SkiaRsParaLayoutPoint* offsets_ptr,
                                            size_t offsets_len,
                                            const SkiaRsParaLayoutPoint* just_shifts_ptr,
                                            size_t just_shifts_len,
                                            size_t pos,
                                            size_t size,
                                            SkiaRsParaLayoutPoint* out_ptr);
float skia_rs_para_layout_run_position_x(const SkiaRsParaLayoutPoint* positions_ptr,
                                         size_t positions_len,
                                         const SkiaRsParaLayoutPoint* just_shifts_ptr,
                                         size_t just_shifts_len,
                                         size_t pos);
float skia_rs_para_layout_run_calc_width(const SkiaRsParaLayoutPoint* positions_ptr,
                                         size_t positions_len,
                                         const SkiaRsParaLayoutPoint* just_shifts_ptr,
                                         size_t just_shifts_len,
                                         size_t start,
                                         size_t end);
bool skia_rs_para_layout_run_is_cursive(uint32_t script);
bool skia_rs_para_layout_run_is_resolved(const uint16_t* glyphs_ptr, size_t len);
float skia_rs_para_layout_run_add_letter_spaces(SkiaRsParaLayoutPoint* positions_ptr,
                                                size_t run_size,
                                                float space);
float skia_rs_para_layout_run_add_letter_spaces_cluster(SkiaRsParaLayoutPoint* positions_ptr,
                                                        size_t run_size,
                                                        size_t start_pos,
                                                        size_t end_pos,
                                                        float space,
                                                        float* out_half_ls);
void skia_rs_para_layout_run_shift_cluster(SkiaRsParaLayoutPoint* positions_ptr,
                                           size_t run_size,
                                           size_t start_pos,
                                           size_t end_pos,
                                           float offset);
SkiaRsParaLayoutLimitingClusters skia_rs_para_layout_run_find_limiting_clusters(
        SkiaRsParaLayoutRange text,
        SkiaRsParaLayoutRange run_text_range,
        SkiaRsParaLayoutRange run_cluster_range,
        bool left_to_right,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len);
SkiaRsParaLayoutPlaceholderMetrics skia_rs_para_layout_run_update_placeholder_metrics(
        uint8_t alignment,
        uint8_t baseline,
        float height,
        float baseline_offset,
        float cur_ascent,
        float cur_descent,
        float height_multiplier,
        float font_size,
        bool use_half_leading,
        float baseline_shift,
        SkiaRsParaLayoutLineMetrics* endline_metrics);
SkiaRsParaLayoutClusterFlags skia_rs_para_layout_cluster_classify(const uint8_t* text_slice_ptr,
                                                                  size_t text_slice_len,
                                                                  SkiaRsParaLayoutRange text_range,
                                                                  const uint32_t* props_ptr,
                                                                  size_t props_len);
size_t skia_rs_para_layout_cluster_round_pos(float s, float width, size_t cluster_size);
float skia_rs_para_layout_cluster_trimmed_width(float pos_x_pos,
                                                float pos_x_start,
                                                float cluster_width);
float skia_rs_para_layout_cluster_size_to_char(size_t run_index,
                                               const uint8_t* text_ptr,
                                               size_t text_len,
                                               const uint32_t* props_ptr,
                                               size_t props_len,
                                               SkiaRsParaLayoutRange text_range,
                                               float cluster_width,
                                               size_t ch,
                                               SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
                                               void* measure_ctx);
float skia_rs_para_layout_cluster_size_from_char(size_t run_index,
                                                 const uint8_t* text_ptr,
                                                 size_t text_len,
                                                 const uint32_t* props_ptr,
                                                 size_t props_len,
                                                 SkiaRsParaLayoutRange text_range,
                                                 float cluster_width,
                                                 size_t ch,
                                                 SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
                                                 void* measure_ctx);

// TextWrapper
struct SkiaRsParaLayoutWrapRunInput {
    bool is_placeholder;
    float ascent;
    float descent;
    float leading;
    float correct_ascent;
    float correct_descent;
    float correct_leading;
    float height_multiplier;
    float font_size;
    bool use_half_leading;
    float baseline_shift;
    uint8_t placeholder_alignment;
    uint8_t placeholder_baseline;
    float placeholder_height;
    float placeholder_baseline_offset;
};

struct SkiaRsParaLayoutWrapClusterInput {
    size_t run_index;
    SkiaRsParaLayoutRange text_range;
    size_t start_pos;
    size_t end_pos;
    float width;
    float trimmed_width_end;
    bool is_whitespace_break;
    bool is_intra_word_break;
    bool is_hard_break;
    bool is_soft_break;
    bool is_soft_hyphen;
};

struct SkiaRsParaLayoutWrapConfig {
    float max_width;
    size_t text_len;
    size_t max_lines;
    uint8_t effective_align;
    bool has_ellipsis;
    bool has_soft_hyphen_string;
    uint32_t text_height_behavior;
    bool apply_rounding_hack;
    bool strut_enabled;
    bool strut_force_height;
    SkiaRsParaLayoutLineMetrics strut_metrics;
    SkiaRsParaLayoutLineMetrics empty_metrics;
    bool ignore_ellipsis_fix;
    bool ignore_ellipsize_truncated_lines;
};

struct SkiaRsParaLayoutPlaceholderUpdate {
    size_t run_index;
    float endline_delta_baselines;
    SkiaRsParaLayoutPlaceholderMetrics metrics;
};

struct SkiaRsParaLayoutWrappedLine {
    SkiaRsParaLayoutRange text_excluding_spaces;
    SkiaRsParaLayoutRange text;
    SkiaRsParaLayoutRange text_including_newlines;
    SkiaRsParaLayoutRange clusters;
    SkiaRsParaLayoutRange clusters_with_ghosts;
    float width_with_spaces;
    size_t start_pos;
    size_t end_pos;
    SkiaRsParaLayoutPoint offset;
    SkiaRsParaLayoutPoint advance;
    SkiaRsParaLayoutLineMetrics metrics;
    bool add_ellipsis;
    bool override_max_run_metrics;
    SkiaRsParaLayoutLineMetrics max_run_metrics;
};

struct SkiaRsParaLayoutWrapResult {
    SkiaRsParaLayoutWrappedLine* lines_ptr;
    size_t lines_len;
    size_t lines_cap;
    SkiaRsParaLayoutPlaceholderUpdate* placeholder_updates_ptr;
    size_t placeholder_updates_len;
    size_t placeholder_updates_cap;
    float height;
    float min_intrinsic_width;
    float max_intrinsic_width;
    float max_width_with_trailing_spaces;
    bool exceeded_max_lines;
    bool set_first_line_ascent_typographic;
    bool set_last_line_descent_typographic;
};

using SkiaRsParaLayoutSoftHyphenWidthCb = float (*)(void* ctx, size_t cluster_index);

bool skia_rs_para_layout_line_breaker_check(float max_width,
                                            bool apply_rounding_hack,
                                            float width);
SkiaRsParaLayoutWrapResult skia_rs_para_layout_wrap_lines(
        const SkiaRsParaLayoutWrapRunInput* runs_ptr,
        size_t runs_len,
        const SkiaRsParaLayoutWrapClusterInput* clusters_ptr,
        size_t clusters_len,
        SkiaRsParaLayoutWrapConfig config,
        SkiaRsParaLayoutSoftHyphenWidthCb shy_cb,
        void* shy_ctx);
void skia_rs_para_layout_free_wrap_result(SkiaRsParaLayoutWrapResult res);

// TextLine
struct SkiaRsParaLayoutLineRunView {
    size_t index;
    SkiaRsParaLayoutRange text_range;
    SkiaRsParaLayoutRange cluster_range;
    size_t cluster_start;
    size_t size;
    SkiaRsParaLayoutPoint advance;
    SkiaRsParaLayoutPoint offset;
    float ascent;
    float descent;
    float leading;
    float correct_ascent;
    float correct_descent;
    float correct_leading;
    float height_multiplier;
    float baseline_shift;
    uint8_t bidi_level;
    bool is_ellipsis;
    bool is_placeholder;
    bool is_cursive_script;
    const SkiaRsParaLayoutPoint* positions_ptr;
    size_t positions_len;
    const SkiaRsParaLayoutPoint* just_shifts_ptr;
    size_t just_shifts_len;
    const uint32_t* cluster_indexes_ptr;
    size_t cluster_indexes_len;
};

struct SkiaRsParaLayoutLineClusterView {
    size_t run_index;
    SkiaRsParaLayoutRange text_range;
    size_t start_pos;
    size_t end_pos;
    float width;
    float half_letter_spacing;
    bool is_whitespace_break;
    bool is_hard_break;
    bool is_ideographic;
    bool is_soft_hyphen;
    bool is_zero_width_default_ignorable;
};

struct SkiaRsParaLayoutTextLineView {
    SkiaRsParaLayoutRange block_range;
    SkiaRsParaLayoutRange text_excluding_spaces;
    SkiaRsParaLayoutRange text;
    SkiaRsParaLayoutRange text_including_newlines;
    SkiaRsParaLayoutRange cluster_range;
    SkiaRsParaLayoutRange ghost_cluster_range;
    const size_t* runs_in_visual_order_ptr;
    size_t runs_in_visual_order_len;
    SkiaRsParaLayoutPoint advance;
    SkiaRsParaLayoutPoint offset;
    float shift;
    float width_with_spaces;
    bool has_ellipsis;
    SkiaRsParaLayoutLineRunView ellipsis_run;
    bool has_hyphen;
    SkiaRsParaLayoutLineRunView hyphen_run;
    SkiaRsParaLayoutLineMetrics sizes;
    SkiaRsParaLayoutLineMetrics max_run_metrics;
    uint8_t ascent_style;
    uint8_t descent_style;
    bool is_first_line;
    bool is_last_line;
    uint8_t para_direction;
    uint8_t para_align;
    bool apply_rounding_hack;
    bool strut_enabled;
    float strut_font_size;
    SkiaRsParaLayoutLineMetrics strut_metrics;
    float max_width_with_trailing_spaces;
    size_t total_clusters_len;
};

struct SkiaRsParaLayoutClipContext {
    size_t run_index;
    bool is_affix_run;
    size_t pos;
    size_t size;
    float text_shift;
    SkiaRsParaLayoutRect clip;
    float excluded_trailing_spaces;
    bool clipping_needed;
};

struct SkiaRsParaLayoutLineInitResult {
    size_t* runs_visual_ptr;
    size_t runs_visual_len;
    size_t runs_visual_cap;
    SkiaRsParaLayoutLineMetrics max_run_metrics;
    float shift;
};

struct SkiaRsParaLayoutFormatPlan {
    uint8_t action;
    float shift;
};

struct SkiaRsParaLayoutClusterShiftOp {
    size_t run_index;
    size_t start_pos;
    size_t end_pos_inclusive_end;
    float shift;
    float prev_shift;
};

struct SkiaRsParaLayoutJustifyResult {
    bool did_justify;
    bool has_new_shift;
    float new_shift;
    float new_advance_x;
    float new_width_with_spaces;
    SkiaRsParaLayoutClusterShiftOp* ops_ptr;
    size_t ops_len;
    size_t ops_cap;
};

struct SkiaRsParaLayoutEllipsisPlan {
    bool hard_broken;
    bool has_update_blocks_text_end;
    size_t update_blocks_text_end;
    bool found;
    size_t chosen_cluster_index;
    size_t shaped_cluster_index;
    float new_advance_x;
    size_t new_cluster_end;
    size_t new_ghost_cluster_end;
    size_t new_text_end;
    size_t new_text_including_newlines_end;
    size_t new_text_excluding_spaces_end;
    size_t ellipsis_cluster_start;
    bool set_width_with_spaces_to_line_width;
};

struct SkiaRsParaLayoutLineMetricsSummary {
    size_t start_index;
    size_t end_excluding_whitespaces;
    size_t end_index;
    size_t end_including_newline;
    bool hard_break;
    double ascent;
    double descent;
    double unscaled_ascent;
    double height;
    double width;
    double left;
    double baseline;
    size_t line_number;
};

using SkiaRsParaLayoutShapeEllipsisCb = float (*)(void* ctx, size_t cluster_index);
using SkiaRsParaLayoutClusterVisitCb =
        bool (*)(void* ctx, size_t cluster_index, size_t seq_index, bool ghost);
using SkiaRsParaLayoutStyleMatchCb = bool (*)(void* ctx, size_t block_a, size_t block_b);
using SkiaRsParaLayoutStyleSegmentCb = void (*)(void* ctx,
                                                SkiaRsParaLayoutRange text_range,
                                                size_t block_index,
                                                SkiaRsParaLayoutClipContext clip_ctx);
using SkiaRsParaLayoutVisualRunCb = bool (*)(void* ctx,
                                             size_t run_index,
                                             uint8_t affix_kind,
                                             float run_offset,
                                             SkiaRsParaLayoutRange text_range,
                                             float* out_width);
using SkiaRsParaLayoutSameFontCb =
        bool (*)(void* ctx, size_t run_a, bool a_is_affix, size_t run_b, bool b_is_affix);

SkiaRsParaLayoutLineInitResult skia_rs_para_layout_line_init(
        size_t first_run_index,
        size_t cluster_base,
        const int32_t* logical_order_ptr,
        size_t logical_order_len,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        SkiaRsParaLayoutRange cluster_range,
        SkiaRsParaLayoutRange ghost_cluster_range);
void skia_rs_para_layout_free_line_init(SkiaRsParaLayoutLineInitResult res);
SkiaRsParaLayoutFormatPlan skia_rs_para_layout_line_format_plan(uint8_t align,
                                                                float max_width,
                                                                float line_width,
                                                                bool ends_with_hard_break,
                                                                uint8_t para_direction);
SkiaRsParaLayoutJustifyResult skia_rs_para_layout_line_justify(
        float max_width,
        float hyphen_advance_x,
        float line_advance_x,
        float line_width_with_spaces,
        uint8_t para_direction,
        const size_t* runs_visual_ptr,
        size_t runs_visual_len,
        size_t run_base,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        size_t cluster_base,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        SkiaRsParaLayoutRange cluster_range,
        SkiaRsParaLayoutRange ghost_cluster_range);
void skia_rs_para_layout_free_justify_result(SkiaRsParaLayoutJustifyResult res);
SkiaRsParaLayoutEllipsisPlan skia_rs_para_layout_line_plan_ellipsis(
        float max_width,
        float initial_advance_x,
        SkiaRsParaLayoutRange cluster_range,
        SkiaRsParaLayoutRange ghost_cluster_range,
        SkiaRsParaLayoutRange text_range,
        SkiaRsParaLayoutRange text_including_newlines,
        SkiaRsParaLayoutRange text_excluding_spaces,
        const uint8_t* text_ptr,
        size_t text_len,
        size_t cluster_base,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        bool ignore_ellipsize_truncated_lines,
        SkiaRsParaLayoutShapeEllipsisCb shape_cb,
        void* shape_ctx);
bool skia_rs_para_layout_line_should_create_soft_hyphen(bool has_ellipsis,
                                                        SkiaRsParaLayoutRange cluster_range,
                                                        SkiaRsParaLayoutRange ghost_cluster_range,
                                                        size_t text_including_newlines_end,
                                                        size_t text_len,
                                                        bool last_cluster_is_soft_hyphen,
                                                        bool hyphen_str_empty);
size_t skia_rs_para_layout_line_affix_block(const SkiaRsParaLayoutRange* block_ranges_ptr,
                                            size_t block_ranges_len,
                                            SkiaRsParaLayoutRange block_range,
                                            SkiaRsParaLayoutRange cluster_text_range,
                                            bool run_ltr);
uint8_t skia_rs_para_layout_line_choose_affix_bidi_level(uint8_t run_bidi_level,
                                                         bool single_run_in_run_dir,
                                                         bool single_run_in_other_dir);
float skia_rs_para_layout_line_corrected_baseline(float line_baseline, float baseline_shift);
SkiaRsParaLayoutRect skia_rs_para_layout_line_extend_height(SkiaRsParaLayoutRect clip,
                                                            float max_run_metrics_height,
                                                            float line_height);
bool skia_rs_para_layout_line_ends_with_hard_break(SkiaRsParaLayoutRange ghost_cluster_range,
                                                   bool last_ghost_is_hard_break,
                                                   bool has_ellipsis,
                                                   size_t total_clusters_len);
SkiaRsParaLayoutClipContext skia_rs_para_layout_line_fast_blob_ctx(
        const SkiaRsParaLayoutTextLineView* line_view,
        const SkiaRsParaLayoutLineRunView* run_view,
        SkiaRsParaLayoutLineClusterView start_cluster,
        SkiaRsParaLayoutLineClusterView end_cluster);
SkiaRsParaLayoutClipContext skia_rs_para_layout_line_measure_run(
        const SkiaRsParaLayoutTextLineView* line_view,
        SkiaRsParaLayoutRange text_range,
        const SkiaRsParaLayoutLineRunView* run_view,
        bool is_affix_run,
        float run_offset_in_line,
        float text_offset_in_run_in_line,
        bool include_ghost_spaces,
        uint32_t adjustment,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx);
void skia_rs_para_layout_line_iterate_clusters_order(const size_t* runs_visual_ptr,
                                                     size_t runs_visual_len,
                                                     size_t run_base,
                                                     const SkiaRsParaLayoutLineRunView* runs_ptr,
                                                     size_t runs_len,
                                                     SkiaRsParaLayoutRange cluster_range,
                                                     SkiaRsParaLayoutRange ghost_cluster_range,
                                                     bool reversed,
                                                     bool include_ghosts,
                                                     SkiaRsParaLayoutClusterVisitCb visit_cb,
                                                     void* visit_ctx);
float skia_rs_para_layout_line_iterate_run_by_styles(
        const SkiaRsParaLayoutTextLineView* line_view,
        uint32_t adjustment,
        const SkiaRsParaLayoutLineRunView* run_view,
        bool is_affix_run,
        float run_offset,
        SkiaRsParaLayoutRange text_range,
        uint32_t style_type,
        const SkiaRsParaLayoutRange* block_ranges_ptr,
        size_t block_ranges_len,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx,
        SkiaRsParaLayoutStyleMatchCb match_cb,
        void* match_ctx,
        SkiaRsParaLayoutStyleSegmentCb seg_cb,
        void* seg_ctx);
void skia_rs_para_layout_line_iterate_visual_runs(
        const SkiaRsParaLayoutTextLineView* line_view,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        bool including_ghost_spaces,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx,
        SkiaRsParaLayoutVisualRunCb visit_cb,
        void* visit_ctx);
SkiaRsParaLayoutTextBoxBuf skia_rs_para_layout_line_get_rects_for_range(
        const SkiaRsParaLayoutTextLineView* line_view,
        SkiaRsParaLayoutRange text_range,
        uint8_t rect_height_style,
        uint8_t rect_width_style,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        const SkiaRsParaLayoutRange* block_ranges_ptr,
        size_t block_ranges_len,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx,
        SkiaRsParaLayoutSameFontCb same_font_cb,
        void* same_font_ctx);
using SkiaRsParaLayoutLineSameFontCb =
        bool (*)(void*, size_t, size_t, bool, size_t, bool);
SkiaRsParaLayoutTextBoxBuf skia_rs_para_layout_lines_get_rects_for_range(
        const SkiaRsParaLayoutTextLineView* line_views_ptr,
        const SkiaRsParaLayoutRange* text_ranges_ptr,
        size_t line_count,
        uint8_t rect_height_style,
        uint8_t rect_width_style,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        const SkiaRsParaLayoutRange* block_ranges_ptr,
        size_t block_ranges_len,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx,
        SkiaRsParaLayoutLineSameFontCb same_font_cb,
        void* same_font_ctx);
SkiaRsParaLayoutPosAffinity skia_rs_para_layout_line_get_glyph_pos(
        const SkiaRsParaLayoutTextLineView* line_view,
        float dx,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        const SkiaRsParaLayoutRange* block_ranges_ptr,
        size_t block_ranges_len,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        const size_t* utf16_for_utf8_ptr,
        size_t utf16_for_utf8_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx);
SkiaRsParaLayoutTextBoxBuf skia_rs_para_layout_line_get_rects_for_placeholders(
        const SkiaRsParaLayoutTextLineView* line_view,
        const SkiaRsParaLayoutLineRunView* runs_ptr,
        size_t runs_len,
        const uint8_t* text_ptr,
        size_t text_len,
        const uint32_t* props_ptr,
        size_t props_len,
        const SkiaRsParaLayoutLineClusterView* clusters_ptr,
        size_t clusters_len,
        const size_t* c_from_cu_ptr,
        size_t c_from_cu_len,
        SkiaRsParaLayoutMeasureUtf8Cb measure_cb,
        void* measure_ctx);
SkiaRsParaLayoutLineMetricsSummary skia_rs_para_layout_line_metrics_summary(
        const SkiaRsParaLayoutTextLineView* line_view,
        size_t line_number,
        bool hard_break,
        const size_t* utf16_for_utf8_ptr,
        size_t utf16_for_utf8_len);

// ParagraphImpl
SkiaRsParaLayoutRange skia_rs_para_layout_text_range_mul(SkiaRsParaLayoutRange a,
                                                         SkiaRsParaLayoutRange b);

struct SkiaRsParaLayoutStatePlan {
    float floor_width;
    uint32_t new_state;
    bool has_set_width;
    float set_width;
};

struct SkiaRsParaLayoutEmptyLayout {
    float width;
    float height;
    float alphabetic_baseline;
    float ideographic_baseline;
    float longest_line;
};

struct SkiaRsParaLayoutCodeUnitScan {
    size_t trailing_spaces;
    bool has_line_breaks;
    bool has_whitespaces_inside;
    bool has_default_ignorables;
};

struct SkiaRsParaLayoutBuildRunInput {
    size_t run_index;
    bool is_placeholder;
    bool left_to_right;
    size_t size;
    SkiaRsParaLayoutRange text_range;
    size_t utf8_begin;
    size_t utf8_end;
    size_t cluster_start;
    float advance_x;
    const uint32_t* cluster_indexes_ptr;
    size_t cluster_indexes_len;
    const SkiaRsParaLayoutPoint* positions_ptr;
    size_t positions_len;
    const SkiaRsParaLayoutPoint* just_shifts_ptr;
    size_t just_shifts_len;
};

struct SkiaRsParaLayoutBuiltCluster {
    size_t run_index;
    SkiaRsParaLayoutRange text_range;
    size_t start_pos;
    size_t end_pos;
    float width;
    float half_letter_spacing;
    bool is_whitespace_break;
    bool is_intra_word_break;
    bool is_hard_break;
    bool is_ideographic;
    bool is_soft_hyphen;
    bool is_zero_width_default_ignorable;
};

struct SkiaRsParaLayoutBuildClustersResult {
    SkiaRsParaLayoutBuiltCluster* clusters_ptr;
    size_t clusters_len;
    size_t clusters_cap;
    SkiaRsParaLayoutRange* run_ranges_ptr;
    size_t run_ranges_len;
    size_t run_ranges_cap;
    size_t* c_from_cu_ptr;
    size_t c_from_cu_len;
    size_t c_from_cu_cap;
    float max_intrinsic_width_delta;
};

struct SkiaRsParaLayoutSpacingBlock {
    SkiaRsParaLayoutRange range;
    float letter_spacing;
    float word_spacing;
};

struct SkiaRsParaLayoutSpacingMode {
    uint8_t mode;
    float letter_spacing;
};

struct SkiaRsParaLayoutSpacingRunMut {
    bool is_placeholder;
    bool left_to_right;
    bool is_cursive_script;
    size_t size;
    SkiaRsParaLayoutRange cluster_range;
    float advance_x;
    SkiaRsParaLayoutPoint* positions_ptr;
    size_t positions_len;
};

struct SkiaRsParaLayoutSpacingClusterMut {
    size_t run_index;
    SkiaRsParaLayoutRange text_range;
    size_t start_pos;
    size_t end_pos;
    float width;
    float half_letter_spacing;
    bool is_whitespace_break;
    bool is_soft_break;
    bool is_zero_width_default_ignorable;
};

struct SkiaRsParaLayoutFastPathLine {
    SkiaRsParaLayoutPoint advance;
    SkiaRsParaLayoutRange text_excluding_spaces;
    SkiaRsParaLayoutRange text_range;
    SkiaRsParaLayoutRange cluster_range;
    SkiaRsParaLayoutRange cluster_range_with_ghosts;
    float width_with_spaces;
    SkiaRsParaLayoutLineMetrics metrics;
    float longest_line;
    float max_intrinsic_width;
    float min_intrinsic_width;
};

struct SkiaRsParaLayoutStateInvalidation {
    bool clear_runs_and_clusters;
    bool clear_lines;
    bool clear_picture;
};

using SkiaRsParaLayoutIsDefaultIgnorableCb = bool (*)(void* ctx, int32_t unichar);

SkiaRsParaLayoutStatePlan skia_rs_para_layout_plan_layout_state(float raw_width,
                                                                bool apply_rounding_hack,
                                                                uint32_t current_state,
                                                                size_t lines_len,
                                                                bool first_line_has_ellipsis,
                                                                float longest_line,
                                                                float old_width);
SkiaRsParaLayoutEmptyLayout skia_rs_para_layout_empty_layout_result(
        float floor_width,
        SkiaRsParaLayoutLineMetrics empty_metrics,
        SkiaRsParaLayoutLineMetrics strut_metrics,
        bool strut_enabled,
        bool force_strut_height);
void skia_rs_para_layout_finalize_intrinsic_widths(float* min_intrinsic,
                                                   float* max_intrinsic,
                                                   bool apply_rounding_hack,
                                                   size_t max_lines,
                                                   bool unlimited_lines,
                                                   bool ellipsized);
SkiaRsParaLayoutCodeUnitScan skia_rs_para_layout_scan_code_unit_props(const uint32_t* props_ptr,
                                                                      size_t props_len,
                                                                      size_t text_len);
SkiaRsParaLayoutBuildClustersResult skia_rs_para_layout_build_cluster_table(
        const uint8_t* text_ptr,
        size_t text_len,
        const SkiaRsParaLayoutBuildRunInput* runs_ptr,
        size_t runs_len,
        uint32_t* props_ptr,
        size_t props_len,
        SkiaRsParaLayoutIsDefaultIgnorableCb is_ignorable_cb,
        void* is_ignorable_ctx);
void skia_rs_para_layout_free_build_clusters(SkiaRsParaLayoutBuildClustersResult res);
SkiaRsParaLayoutSpacingMode skia_rs_para_layout_classify_spacing(
        const SkiaRsParaLayoutSpacingBlock* blocks_ptr,
        size_t blocks_len,
        size_t text_len,
        size_t runs_len,
        bool has_whitespaces_inside,
        bool letter_spacing_by_css_spec,
        bool has_default_ignorables);
void skia_rs_para_layout_apply_complex_spacing(SkiaRsParaLayoutSpacingRunMut* runs_ptr,
                                               size_t runs_len,
                                               SkiaRsParaLayoutSpacingClusterMut* clusters_ptr,
                                               size_t clusters_len,
                                               const SkiaRsParaLayoutSpacingBlock* blocks_ptr,
                                               size_t blocks_len,
                                               bool letter_spacing_by_css_spec);
SkiaRsParaLayoutFastPathLine skia_rs_para_layout_single_run_fast_path(
        size_t text_len,
        size_t trailing_spaces_text_idx,
        float run_advance_x,
        float run_ascent,
        float run_descent,
        float run_leading,
        float run_correct_ascent,
        float run_correct_descent,
        float run_correct_leading,
        float run_baseline_shift,
        uint32_t text_height_behavior,
        bool strut_enabled,
        bool strut_force_height,
        SkiaRsParaLayoutLineMetrics strut_metrics,
        const float* cluster_widths_ptr,
        const bool* cluster_is_ws_ptr,
        size_t clusters_len);
bool skia_rs_para_layout_format_lines_should_clear(float max_width,
                                                   uint8_t effective_align,
                                                   uint8_t para_direction);
SkiaRsParaLayoutLineMetrics skia_rs_para_layout_resolve_strut(float font_ascent,
                                                              float font_descent,
                                                              float font_leading,
                                                              float strut_font_size,
                                                              float strut_height,
                                                              float strut_leading_param,
                                                              bool height_override,
                                                              bool half_leading,
                                                              bool force_strut_height);
SkiaRsParaLayoutLineMetrics skia_rs_para_layout_compute_empty_metrics(
        float font_ascent,
        float font_descent,
        float font_leading,
        bool empty_paragraph,
        float style_font_size,
        float style_height,
        bool style_height_override,
        bool style_half_leading,
        uint32_t text_height_behavior,
        bool strut_enabled,
        bool force_strut_height,
        SkiaRsParaLayoutLineMetrics strut_metrics);
SkiaRsParaLayoutRange skia_rs_para_layout_find_all_blocks(
        const SkiaRsParaLayoutRange* block_ranges_ptr,
        size_t block_ranges_len,
        SkiaRsParaLayoutRange text_range);
SkiaRsParaLayoutUsizeBuf skia_rs_para_layout_count_surrounding_graphemes(
        const uint32_t* props_ptr,
        size_t props_len,
        size_t text_len,
        SkiaRsParaLayoutRange text_range);
size_t skia_rs_para_layout_find_prev_grapheme(const uint32_t* props_ptr,
                                              size_t props_len,
                                              size_t utf8);
size_t skia_rs_para_layout_find_next_grapheme(const uint32_t* props_ptr,
                                              size_t props_len,
                                              size_t text_len,
                                              size_t utf8);
size_t skia_rs_para_layout_find_next_glyph_cluster(const uint32_t* props_ptr,
                                                   size_t props_len,
                                                   size_t text_len,
                                                   size_t utf8);
size_t skia_rs_para_layout_find_prev_glyph_cluster(const uint32_t* props_ptr,
                                                   size_t props_len,
                                                   size_t utf8);
bool skia_rs_para_layout_map_utf16_range_for_rects(uint32_t start,
                                                   uint32_t end,
                                                   size_t text_len,
                                                   const size_t* utf8_for_utf16_ptr,
                                                   size_t utf8_for_utf16_len,
                                                   const uint32_t* props_ptr,
                                                   size_t props_len,
                                                   SkiaRsParaLayoutRange* out_range);
size_t skia_rs_para_layout_select_line_for_y(const SkiaRsParaLayoutPoint* line_y_and_h_ptr,
                                             size_t lines_len,
                                             float dy);
SkiaRsParaLayoutRange skia_rs_para_layout_find_word_boundary(const size_t* words_ptr,
                                                             size_t words_len,
                                                             uint32_t offset);
int32_t skia_rs_para_layout_find_line_number_at(const SkiaRsParaLayoutRange* ranges_ptr,
                                                size_t ranges_len,
                                                size_t text_len,
                                                size_t code_unit_index);
size_t skia_rs_para_layout_find_font_run_at(const SkiaRsParaLayoutRange* ranges_ptr,
                                            size_t ranges_len,
                                            size_t code_unit_index);
SkiaRsParaLayoutStateInvalidation skia_rs_para_layout_plan_set_state(uint32_t old_state,
                                                                     uint32_t new_state);

}  // extern "C"

// Verify ABI layout compatibility for zero-copy SkPoint* -> SkiaRsParaLayoutPoint* casts
static_assert(sizeof(SkPoint) == sizeof(SkiaRsParaLayoutPoint) &&
              alignof(SkPoint) == alignof(SkiaRsParaLayoutPoint));
static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));

namespace skia {
namespace textlayout {

namespace {

inline SkiaRsParaLayoutRange to_ffi_range(SkRange<size_t> r) { return {r.start, r.end}; }
inline SkRange<size_t> from_ffi_range(SkiaRsParaLayoutRange r) { return {r.start, r.end}; }

inline SkiaRsParaLayoutRect to_ffi_rect(const SkRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}
inline SkRect from_ffi_rect(const SkiaRsParaLayoutRect& r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkiaRsParaLayoutPoint to_ffi_point(SkPoint p) { return {p.fX, p.fY}; }
inline SkPoint from_ffi_point(SkiaRsParaLayoutPoint p) { return SkPoint::Make(p.x, p.y); }

inline SkiaRsParaLayoutDecorMetrics to_ffi_decor_metrics(const SkFontMetrics& m) {
    return {
        m.fFlags,
        m.fXHeight,
        m.fUnderlineThickness,
        m.fUnderlinePosition,
        m.fStrikeoutThickness,
        m.fStrikeoutPosition,
    };
}

inline ParagraphPainter::DecorationStyle make_decor_style(const SkiaRsParaLayoutDecorPaint& p) {
    std::optional<ParagraphPainter::DashPathEffect> dash;
    if (p.has_dash) {
        dash.emplace(p.dash_on, p.dash_off);
    }
    return ParagraphPainter::DecorationStyle(p.color, p.stroke_width, dash);
}

inline SkiaRsParaLayoutLineMetrics to_ffi_line_metrics(const InternalLineMetrics& m) {
    return {
        m.ascent(),
        m.descent(),
        m.leading(),
        m.rawAscent(),
        m.rawDescent(),
        // Note: InternalLineMetrics::rawLeading is private; see macro inside friends below.
        m.leading(),
        m.getForceStrut(),
    };
}

inline InternalLineMetrics from_ffi_line_metrics(const SkiaRsParaLayoutLineMetrics& m) {
    InternalLineMetrics res(
            m.ascent, m.descent, m.leading, m.raw_ascent, m.raw_descent, m.raw_leading);
    res.setForceStrut(m.force_strut);
    return res;
}

inline SkiaRsParaLayoutLineClusterView to_ffi_line_cluster(const Cluster& c) {
    return {
        c.runIndex(),
        to_ffi_range(c.textRange()),
        c.startPos(),
        c.endPos(),
        c.width(),
        c.getHalfLetterSpacing(),
        c.isWhitespaceBreak(),
        c.isHardBreak(),
        c.isIdeographic(),
        c.isSoftHyphen(),
        c.isZeroWidthDefaultIgnorable(),
    };
}

float measure_utf8_cb(void* ctx, size_t run_index, size_t start, size_t len) {
    ParagraphImpl* owner = static_cast<ParagraphImpl*>(ctx);
    const SkFont& font = owner->run(run_index).font();
    const char* text = owner->text().data();
    return font.measureText(text + start, len, SkTextEncoding::kUTF8);
}

bool is_single_bidi_run(SkUnicode* unicode, const SkString& text, SkUnicode::TextDirection dir) {
    std::vector<SkUnicode::BidiRegion> regions;
    return unicode->getBidiRegions(text.c_str(), SkToInt(text.size()), dir, &regions) &&
           regions.size() <= 1;
}

SkScalar soft_hyphen_width_for_cluster(ParagraphImpl* owner,
                                       const SkString* softHyphen,
                                       const Cluster* cluster) {
    if (softHyphen == nullptr || !cluster->isSoftHyphen() ||
        cluster->textRange().end >= owner->text().size()) {
        return 0;
    }
    const SkFont& font = cluster->run(owner).font();
    AutoSTArray<8, SkGlyphID> glyphs(softHyphen->size());
    size_t glyphCount = font.textToGlyphs(
            softHyphen->c_str(), softHyphen->size(), SkTextEncoding::kUTF8, glyphs);
    bool resolved = glyphCount > 0;
    for (size_t i = 0; i < glyphCount; ++i) {
        if (glyphs[i] == 0) {
            resolved = false;
            break;
        }
    }
    if (resolved) {
        return font.measureText(softHyphen->c_str(), softHyphen->size(), SkTextEncoding::kUTF8);
    }
    auto hyphenRun = TextLine::ShapeString(
            owner, owner->findAllBlocks(cluster->textRange()), *softHyphen, cluster);
    return hyphenRun ? hyphenRun->advance().fX : 0;
}

}  // namespace

// Helper macros used inside friend classes (`TextLine`, `ParagraphImpl`) to access private fields.
#define SKIA_RS_LINE_METRICS_TO_FFI(m)                                            \
    SkiaRsParaLayoutLineMetrics {                                                 \
        (m).fAscent, (m).fDescent, (m).fLeading, (m).fRawAscent, (m).fRawDescent, \
        (m).fRawLeading, (m).fForceStrut                                          \
    }

#define SKIA_RS_MAKE_LINE_RUN_VIEW(r)                                                             \
    SkiaRsParaLayoutLineRunView {                                                                 \
        (r).fIndex,                                                                               \
        to_ffi_range((r).fTextRange),                                                             \
        to_ffi_range((r).fClusterRange),                                                          \
        (r).fClusterStart,                                                                        \
        (r).size(),                                                                               \
        to_ffi_point((r).advance()),                                                              \
        to_ffi_point((r).fOffset),                                                                \
        (r).fFontMetrics.fAscent,                                                                 \
        (r).fFontMetrics.fDescent,                                                                \
        (r).fFontMetrics.fLeading,                                                                \
        (r).fCorrectAscent,                                                                       \
        (r).fCorrectDescent,                                                                      \
        (r).fCorrectLeading,                                                                      \
        (r).fHeightMultiplier,                                                                    \
        (r).fBaselineShift,                                                                       \
        (r).fBidiLevel,                                                                           \
        (r).fEllipsis,                                                                            \
        (r).isPlaceholder(),                                                                      \
        (r).isCursiveScript(),                                                                    \
        reinterpret_cast<const SkiaRsParaLayoutPoint*>((r).fGlyphData->positions()),              \
        (r).size() + 1,                                                                           \
        reinterpret_cast<const SkiaRsParaLayoutPoint*>((r).fJustificationShifts.data()),          \
        static_cast<size_t>((r).fJustificationShifts.size()),                                     \
        (r).fGlyphData->clusterIndexes(),                                                         \
        (r).size() + 1,                                                                           \
    }

// ============================================================================
// 1. ParagraphPainterImpl
// ============================================================================

ParagraphPainter::DashPathEffect::DashPathEffect(SkScalar onLength, SkScalar offLength)
        : fOnLength(onLength), fOffLength(offLength) {}

ParagraphPainter::DecorationStyle::DecorationStyle()
        : ParagraphPainter::DecorationStyle(SK_ColorTRANSPARENT, 0, std::nullopt) {}

ParagraphPainter::DecorationStyle::DecorationStyle(SkColor color,
                                                   SkScalar strokeWidth,
                                                   std::optional<DashPathEffect> dashPathEffect)
        : fColor(color), fStrokeWidth(strokeWidth), fDashPathEffect(dashPathEffect) {
    auto p = skia_rs_para_layout_painter_decor_params(
            color,
            strokeWidth,
            dashPathEffect.has_value(),
            dashPathEffect ? dashPathEffect->fOnLength : 0.0f,
            dashPathEffect ? dashPathEffect->fOffLength : 0.0f);
    fPaint.setStyle(p.is_stroke ? SkPaint::kStroke_Style : SkPaint::kFill_Style);
    fPaint.setAntiAlias(p.anti_alias);
    fPaint.setColor(p.color);
    fPaint.setStrokeWidth(p.stroke_width);

    if (p.has_dash) {
        const std::array<SkScalar, 4> intervals = {
            p.dash_intervals[0], p.dash_intervals[1], p.dash_intervals[2], p.dash_intervals[3]};
        fPaint.setPathEffect(SkPathEffect::MakeCompose(
                SkDashPathEffect::Make(intervals, 0.0f), SkDiscretePathEffect::Make(0, 0)));
    }
}

CanvasParagraphPainter::CanvasParagraphPainter(SkCanvas* canvas) : fCanvas(canvas) {}

void CanvasParagraphPainter::drawTextBlob(const sk_sp<SkTextBlob>& blob,
                                          SkScalar x,
                                          SkScalar y,
                                          const SkPaintOrID& paint) {
    SkASSERT(std::holds_alternative<SkPaint>(paint));
    fCanvas->drawTextBlob(blob, x, y, std::get<SkPaint>(paint));
}

void CanvasParagraphPainter::drawTextShadow(const sk_sp<SkTextBlob>& blob,
                                            SkScalar x,
                                            SkScalar y,
                                            SkColor color,
                                            SkScalar blurSigma) {
    SkPaint paint;
    paint.setColor(color);
    if (skia_rs_para_layout_painter_shadow_needs_blur(blurSigma)) {
        sk_sp<SkMaskFilter> filter =
                SkMaskFilter::MakeBlur(kNormal_SkBlurStyle, blurSigma, false);
        paint.setMaskFilter(filter);
    }
    fCanvas->drawTextBlob(blob, x, y, paint);
}

void CanvasParagraphPainter::drawRect(const SkRect& rect, const SkPaintOrID& paint) {
    SkASSERT(std::holds_alternative<SkPaint>(paint));
    fCanvas->drawRect(rect, std::get<SkPaint>(paint));
}

void CanvasParagraphPainter::drawFilledRect(const SkRect& rect,
                                            const DecorationStyle& decorStyle) {
    SkPaint p(decorStyle.skPaint());
    p.setStroke(false);
    fCanvas->drawRect(rect, p);
}

void CanvasParagraphPainter::drawPath(const SkPath& path, const DecorationStyle& decorStyle) {
    fCanvas->drawPath(path, decorStyle.skPaint());
}

void CanvasParagraphPainter::drawLine(SkScalar x0,
                                      SkScalar y0,
                                      SkScalar x1,
                                      SkScalar y1,
                                      const DecorationStyle& decorStyle) {
    fCanvas->drawLine(x0, y0, x1, y1, decorStyle.skPaint());
}

void CanvasParagraphPainter::clipRect(const SkRect& rect) { fCanvas->clipRect(rect); }

void CanvasParagraphPainter::translate(SkScalar dx, SkScalar dy) { fCanvas->translate(dx, dy); }

void CanvasParagraphPainter::save() { fCanvas->save(); }

void CanvasParagraphPainter::restore() { fCanvas->restore(); }

// ============================================================================
// 2. Decorations
// ============================================================================

void Decorations::paint(ParagraphPainter* painter,
                        const TextStyle& textStyle,
                        const TextLine::ClipContext& context,
                        SkScalar baseline) {
    if (textStyle.getDecorationType() == TextDecoration::kNoDecoration) {
        return;
    }

    TextStyle tempStyle = textStyle;
    tempStyle.setTypeface(context.run->font().refTypeface());
    tempStyle.getFontMetrics(&fFontMetrics);

    auto plan = skia_rs_para_layout_decor_plan(
            static_cast<uint32_t>(textStyle.getDecorationType()),
            static_cast<uint32_t>(textStyle.getDecorationMode()),
            static_cast<uint32_t>(textStyle.getDecorationStyle()),
            textStyle.getDecorationColor(),
            textStyle.getColor(),
            textStyle.getDecorationThicknessMultiplier(),
            textStyle.getFontSize(),
            to_ffi_decor_metrics(fFontMetrics),
            context.run->correctAscent(),
            context.run->ascent(),
            context.run->baselineShift(),
            to_ffi_rect(context.clip),
            context.fTextShift);

    fThickness = plan.thickness;
    fPosition = plan.last_position;

    for (size_t i = 0; i < plan.ops_len; ++i) {
        const auto& op = plan.ops_ptr[i];
        fDecorStyle = make_decor_style(op.paint);
        switch (op.kind) {
            case 0: {  // Wavy
                calculateWaves(textStyle, context.clip);
                fPath = fPath.makeOffset(op.x, op.y);
                painter->drawPath(fPath, fDecorStyle);
                break;
            }
            case 1: {  // FilledRect
                painter->drawFilledRect(from_ffi_rect(op.rect1), fDecorStyle);
                break;
            }
            case 2: {  // Line
                painter->drawLine(op.x, op.y, op.x1_or_width, op.y, fDecorStyle);
                break;
            }
            case 3: {  // Gaps
                painter->translate(op.text_shift, 0);
                calculateGaps(context, from_ffi_rect(op.rect1), baseline, op.halo);
                painter->drawPath(fPath, fDecorStyle);
                if (op.has_rect2) {
                    calculateGaps(context, from_ffi_rect(op.rect2), baseline, op.halo);
                    painter->drawPath(fPath, fDecorStyle);
                }
                break;
            }
            default:
                break;
        }
    }

    skia_rs_para_layout_free_decor_plan(plan);
}

void Decorations::calculateGaps(const TextLine::ClipContext& context,
                                const SkRect& rect,
                                SkScalar baseline,
                                SkScalar halo) {
    SkTextBlobBuilder builder;
    context.run->copyTo(builder, SkToU32(context.pos), context.size);
    sk_sp<SkTextBlob> blob = builder.make();
    if (!blob) {
        return;
    }

    SkScalar bounds[2];
    skia_rs_para_layout_decor_gap_bounds(to_ffi_rect(rect), baseline, bounds);
    const SkPaint& decorPaint = fDecorStyle.skPaint();
    auto count = blob->getIntercepts(bounds, nullptr, &decorPaint);
    TArray<SkScalar> intersections(count);
    intersections.resize(count);
    blob->getIntercepts(bounds, intersections.data(), &decorPaint);

    auto gaps = skia_rs_para_layout_decor_gaps(
            to_ffi_rect(rect), halo, intersections.data(), static_cast<size_t>(intersections.size()));

    SkPathBuilder path;
    path.moveTo(gaps.initial_move_x, gaps.y);
    for (size_t i = 0; i < gaps.segs_len; ++i) {
        const auto& seg = gaps.segs_ptr[i];
        if (i > 0) {
            path.moveTo(seg.x0, seg.y);
        }
        path.lineTo(seg.x1, seg.y);
    }
    if (gaps.has_trailing_move) {
        path.moveTo(gaps.trailing_move_x, gaps.y);
    }
    fPath = path.detach();

    skia_rs_para_layout_free_gap_result(gaps);
}

void Decorations::calculateThickness(TextStyle textStyle, sk_sp<SkTypeface> typeface) {
    textStyle.setTypeface(std::move(typeface));
    textStyle.getFontMetrics(&fFontMetrics);
    fThickness = skia_rs_para_layout_decor_thickness(
            textStyle.getFontSize(),
            to_ffi_decor_metrics(fFontMetrics),
            static_cast<uint32_t>(textStyle.getDecorationType()),
            textStyle.getDecorationThicknessMultiplier());
}

void Decorations::calculatePosition(TextDecoration decoration, SkScalar ascent) {
    fPosition = skia_rs_para_layout_decor_position(static_cast<uint32_t>(decoration),
                                                   ascent,
                                                   to_ffi_decor_metrics(fFontMetrics),
                                                   fThickness);
}

void Decorations::calculatePaint(const TextStyle& textStyle) {
    auto p = skia_rs_para_layout_decor_paint(textStyle.getFontSize(),
                                             static_cast<uint32_t>(textStyle.getDecorationStyle()),
                                             textStyle.getDecorationColor(),
                                             textStyle.getColor(),
                                             fThickness);
    fDecorStyle = make_decor_style(p);
}

void Decorations::calculateWaves(const TextStyle& textStyle, SkRect clip) {
    auto waves = skia_rs_para_layout_decor_waves(clip.width(), fThickness);
    SkPathBuilder builder;
    builder.moveTo(0, 0);
    for (size_t i = 0; i < waves.len; ++i) {
        const auto& q = waves.ptr[i];
        builder.rQuadTo(q.dx1, q.dy1, q.dx2, q.dy2);
    }
    fPath = builder.detach();
    skia_rs_para_layout_free_wave_buf(waves);
}

// ============================================================================
// 3. ParagraphBuilderImpl
// ============================================================================

std::unique_ptr<ParagraphBuilder> ParagraphBuilder::make(const ParagraphStyle& style,
                                                         sk_sp<FontCollection> fontCollection,
                                                         sk_sp<SkUnicode> unicode) {
    return ParagraphBuilderImpl::make(style, std::move(fontCollection), std::move(unicode));
}

std::unique_ptr<ParagraphBuilder> ParagraphBuilderImpl::make(const ParagraphStyle& style,
                                                             sk_sp<FontCollection> fontCollection,
                                                             sk_sp<SkUnicode> unicode) {
    return std::make_unique<ParagraphBuilderImpl>(
            style, std::move(fontCollection), std::move(unicode));
}

ParagraphBuilderImpl::ParagraphBuilderImpl(const ParagraphStyle& style,
                                           sk_sp<FontCollection> fontCollection,
                                           sk_sp<SkUnicode> unicode)
        : ParagraphBuilder()
        , fUtf8()
        , fFontCollection(std::move(fontCollection))
        , fParagraphStyle(style)
        , fUnicode(std::move(unicode))
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
        , fTextIsFinalized(false)
        , fUsingClientInfo(false)
#endif
{
    SkASSERT(fFontCollection);
    startStyledBlock();
}

ParagraphBuilderImpl::~ParagraphBuilderImpl() = default;

void ParagraphBuilderImpl::pushStyle(const TextStyle& style) {
    fTextStyles.push_back(style);
    const bool same = !fStyledBlocks.empty() && fStyledBlocks.back().fStyle == style;
    const size_t lastEnd = fStyledBlocks.empty() ? 0 : fStyledBlocks.back().fRange.end;
    if (skia_rs_para_layout_builder_push_needs_new_block(
                fStyledBlocks.empty(), lastEnd, fUtf8.size(), same)) {
        startStyledBlock();
    }
}

void ParagraphBuilderImpl::pop() {
    if (!fTextStyles.empty()) {
        fTextStyles.pop_back();
    } else {
        SkDEBUGF("SkParagraphBuilder.Pop() called too many times.\n");
    }
    this->startStyledBlock();
}

const TextStyle& ParagraphBuilderImpl::internalPeekStyle() {
    if (fTextStyles.empty()) {
        return fParagraphStyle.getTextStyle();
    } else {
        return fTextStyles.back();
    }
}

TextStyle ParagraphBuilderImpl::peekStyle() { return this->internalPeekStyle(); }

void ParagraphBuilderImpl::addText(const std::u16string& text) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    SkASSERT(!fTextIsFinalized);
#endif
    auto utf8 = SkUnicode::convertUtf16ToUtf8(text);
    fUtf8.append(utf8);
}

void ParagraphBuilderImpl::addText(const char* text) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    SkASSERT(!fTextIsFinalized);
#endif
    fUtf8.append(text);
}

void ParagraphBuilderImpl::addText(const char* text, size_t len) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    SkASSERT(!fTextIsFinalized);
#endif
    fUtf8.append(text, len);
}

void ParagraphBuilderImpl::addPlaceholder(const PlaceholderStyle& placeholderStyle) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    SkASSERT(!fTextIsFinalized);
#endif
    addPlaceholder(placeholderStyle, false);
}

void ParagraphBuilderImpl::addPlaceholder(const PlaceholderStyle& placeholderStyle, bool lastOne) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    SkASSERT(!fTextIsFinalized || lastOne);
#endif
    if (skia_rs_para_layout_builder_placeholder_needs_end_run(fUtf8.size(), lastOne)) {
        this->endRunIfNeeded();
    }

    auto plan = skia_rs_para_layout_builder_plan_placeholder(
            fUtf8.size(),
            static_cast<size_t>(fStyledBlocks.size()),
            !fPlaceholders.empty(),
            fPlaceholders.empty() ? 0 : fPlaceholders.back().fBlocksBefore.end,
            fPlaceholders.empty() ? 0 : fPlaceholders.back().fRange.end,
            lastOne);

    BlockRange stylesBefore = from_ffi_range(plan.blocks_before);
    TextRange textBefore = from_ffi_range(plan.text_before);
    auto topStyle = internalPeekStyle();
    if (plan.emit_placeholder_glyph) {
        pushStyle(topStyle.cloneForPlaceholder());
        addText(std::u16string(1ull, 0xFFFC));
        pop();
    }
    auto end = fUtf8.size();
    fPlaceholders.emplace_back(
            plan.placeholder_start, end, placeholderStyle, topStyle, stylesBefore, textBefore);
}

void ParagraphBuilderImpl::endRunIfNeeded() {
    const uint8_t action = skia_rs_para_layout_builder_end_run_action(
            fStyledBlocks.empty(),
            fStyledBlocks.empty() ? 0 : fStyledBlocks.back().fRange.start,
            fUtf8.size());
    if (action == 1) {
        fStyledBlocks.pop_back();
    } else if (action == 2) {
        fStyledBlocks.back().fRange.end = fUtf8.size();
    }
}

void ParagraphBuilderImpl::startStyledBlock() {
    endRunIfNeeded();
    fStyledBlocks.emplace_back(fUtf8.size(), fUtf8.size(), internalPeekStyle());
}

void ParagraphBuilderImpl::finalize() {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    if (fTextIsFinalized) {
        return;
    }
#endif
    if (skia_rs_para_layout_builder_finalize_needs_end_run(fUtf8.size())) {
        this->endRunIfNeeded();
    }
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    fTextIsFinalized = true;
#endif
}

std::unique_ptr<Paragraph> ParagraphBuilderImpl::Build() {
    this->finalize();
    this->addPlaceholder(PlaceholderStyle(), true);

    fUTF8IndexForUTF16Index.clear();
    fUTF16IndexForUTF8Index.clear();

    SkASSERT_RELEASE(fUnicode);
    return std::make_unique<ParagraphImpl>(
            fUtf8, fParagraphStyle, fStyledBlocks, fPlaceholders, fFontCollection, fUnicode);
}

SkSpan<char> ParagraphBuilderImpl::getText() {
    this->finalize();
    return SkSpan<char>(fUtf8.isEmpty() ? nullptr : fUtf8.data(), fUtf8.size());
}

const ParagraphStyle& ParagraphBuilderImpl::getParagraphStyle() const { return fParagraphStyle; }

void ParagraphBuilderImpl::ensureUTF16Mapping() {
    fillUTF16MappingOnce([&] {
        SkUnicode::extractUtfConversionMapping(
                this->getText(),
                [&](size_t index) { fUTF8IndexForUTF16Index.emplace_back(index); },
                [&](size_t index) { fUTF16IndexForUTF8Index.emplace_back(index); });
    });
}

void ParagraphBuilderImpl::Reset() {
    fTextStyles.clear();
    fUtf8.reset();
    fStyledBlocks.clear();
    fPlaceholders.clear();
    fUTF8IndexForUTF16Index.clear();
    fUTF16IndexForUTF8Index.clear();
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    fWordsUtf16.clear();
    fGraphemeBreaksUtf8.clear();
    fLineBreaksUtf8.clear();
    fTextIsFinalized = false;
#endif
    startStyledBlock();
}

bool ParagraphBuilderImpl::RequiresClientICU() {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    return true;
#else
    return false;
#endif
}

// ============================================================================
// 4. Run & Cluster
// ============================================================================

sk_sp<Run::GlyphData> Run::GlyphData::Make(size_t n, bool hasOffsets) {
    static_assert(alignof(GlyphData) >= alignof(SkPoint));
    static_assert(alignof(SkPoint) == alignof(uint32_t) && alignof(uint32_t) >= alignof(SkGlyphID));
    void* mem = sk_malloc_throw(sizeof(GlyphData) + (n + 1) * (sizeof(SkPoint) + sizeof(uint32_t)) +
                                (hasOffsets ? SkAlign2(n) : n) * sizeof(SkGlyphID) +
                                (hasOffsets ? n * sizeof(SkPoint) : 0));
    GlyphData* data = new (mem) GlyphData;
    data->fSize = n;
    data->fHasOffsets = hasOffsets;
    return sk_sp<GlyphData>(data);
}

Run::Run(ParagraphImpl* owner,
         const SkShaper::RunHandler::RunInfo& info,
         size_t firstChar,
         SkScalar heightMultiplier,
         bool useHalfLeading,
         SkScalar baselineShift,
         size_t index,
         SkScalar offsetX)
        : fOwner(owner)
        , fTextRange(firstChar + info.utf8Range.begin(), firstChar + info.utf8Range.end())
        , fClusterRange(EMPTY_CLUSTERS)
        , fFont(info.fFont)
        , fClusterStart(firstChar)
        , fHeightMultiplier(heightMultiplier)
        , fUseHalfLeading(useHalfLeading)
        , fBaselineShift(baselineShift) {
    fBidiLevel = info.fBidiLevel;
    fScript = info.fScript;
    fLanguage = info.fLanguage;
    fAdvance = info.fAdvance;
    fIndex = index;
    fUtf8Range = info.utf8Range;
    fOffset = SkVector::Make(offsetX, 0);

    info.fFont.getMetrics(&fFontMetrics);
    this->calculateMetrics();

    fEllipsis = false;
    fPlaceholderIndex = std::numeric_limits<size_t>::max();
}

void Run::setEndOfRun() {
    fGlyphData->positions()[this->size()] = fOffset + fAdvance;
    fGlyphData->clusterIndexes()[this->size()] =
            this->leftToRight() ? fUtf8Range.end() : fUtf8Range.begin();
}

void Run::allocateGlyphData(size_t glyphCount, bool hasOffsets) {
    fGlyphData = GlyphData::Make(glyphCount, hasOffsets);
    this->setEndOfRun();
}

SkShaper::RunHandler::Buffer Run::newRunBuffer(ShapingBuffer* buffer, size_t glyphCount) {
    this->allocateGlyphData(glyphCount, /*hasOffsets=*/false);
    if (buffer->fOffsets.size() < SkToInt(glyphCount)) {
        buffer->fOffsets.resize_back(SkToInt(glyphCount));
    }
    return {fGlyphData->glyphs(),
            fGlyphData->positions(),
            buffer->fOffsets.data(),
            fGlyphData->clusterIndexes(),
            fOffset};
}

void Run::commit(const ShapingBuffer& buffer) {
    const size_t n = this->size();
    const SkPoint* offsets = buffer.fOffsets.data();
    if (!skia_rs_para_layout_run_has_nonzero_offsets(
                reinterpret_cast<const SkiaRsParaLayoutPoint*>(offsets), n)) {
        return;
    }
    sk_sp<GlyphData> data = GlyphData::Make(n, /*hasOffsets=*/true);
    memcpy(data->positions(),
           fGlyphData->positions(),
           (n + 1) * (sizeof(SkPoint) + sizeof(uint32_t)) + n * sizeof(SkGlyphID));
    memcpy(data->offsets(), offsets, n * sizeof(SkPoint));
    fGlyphData = std::move(data);
}

void Run::calculateMetrics() {
    auto m = skia_rs_para_layout_run_calc_metrics(fFontMetrics.fAscent,
                                                  fFontMetrics.fDescent,
                                                  fFontMetrics.fLeading,
                                                  fHeightMultiplier,
                                                  fFont.getSize(),
                                                  fUseHalfLeading);
    fCorrectAscent = m.correct_ascent;
    fCorrectDescent = m.correct_descent;
    fCorrectLeading = m.correct_leading;
}

void Run::copyTo(SkTextBlobBuilder& builder, size_t pos, size_t size) const {
    SkASSERT(pos + size <= this->size());
    const auto& blobBuffer = builder.allocRunPos(fFont, SkToInt(size));
    sk_careful_memcpy(blobBuffer.glyphs, fGlyphData->glyphs() + pos, size * sizeof(SkGlyphID));

    const SkPoint* offsets = fGlyphData->offsets();
    skia_rs_para_layout_run_copy_positions(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()),
            this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(offsets),
            offsets ? this->size() : 0,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()),
            pos,
            size,
            reinterpret_cast<SkiaRsParaLayoutPoint*>(blobBuffer.points()));
}

std::tuple<bool, ClusterIndex, ClusterIndex> Run::findLimitingClusters(TextRange text) const {
    // Cluster index lookup delegates to Rust via owner's clusterIndex table when non-empty.
    if (text.width() == 0) {
        if (text.end > this->fTextRange.start) {
            ClusterIndex index = fOwner->clusterIndex(text.end - 1);
            return std::make_tuple(true, index, index);
        } else {
            return std::make_tuple(false, 0, 0);
        }
    }
    ClusterRange clusterRange;
    bool found = true;
    if (leftToRight()) {
        found = clusterRange.start != fClusterRange.end;
        clusterRange.start = fOwner->clusterIndex(text.start);
        clusterRange.end = fOwner->clusterIndex(text.end - 1);
    } else {
        clusterRange.start = fOwner->clusterIndex(text.end);
        clusterRange.end = fOwner->clusterIndex(text.start + 1);
        found = clusterRange.end != fClusterRange.start;
    }
    return std::make_tuple(found, clusterRange.start, clusterRange.end);
}

std::tuple<bool, TextIndex, TextIndex> Run::findLimitingGlyphClusters(TextRange text) const {
    TextIndex start = fOwner->findPreviousGlyphClusterBoundary(text.start);
    TextIndex end = fOwner->findNextGlyphClusterBoundary(text.end);
    return std::make_tuple(true, start, end);
}

std::tuple<bool, TextIndex, TextIndex> Run::findLimitingGraphemes(TextRange text) const {
    TextIndex start = fOwner->findPreviousGraphemeBoundary(text.start);
    TextIndex end = fOwner->findNextGraphemeBoundary(text.end);
    return std::make_tuple(true, start, end);
}

void Run::iterateThroughClusters(const ClusterVisitor& visitor) {
    for (size_t index = 0; index < fClusterRange.width(); ++index) {
        auto correctIndex =
                leftToRight() ? fClusterRange.start + index : fClusterRange.end - index - 1;
        auto cluster = &fOwner->cluster(correctIndex);
        visitor(cluster);
    }
}

void Run::addSpacesAtTheEnd(SkScalar space, Cluster* cluster) {
    fAdvance.fX += space;
    cluster->space(space);
}

SkScalar Run::addLetterSpacesEvenly(SkScalar space) {
    SkScalar shift = skia_rs_para_layout_run_add_letter_spaces(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size(), space);
    fAdvance.fX += shift;
    return shift;
}

SkScalar Run::addLetterSpacesEvenly(SkScalar space, Cluster* cluster) {
    SkScalar halfLs = 0;
    SkScalar shift = skia_rs_para_layout_run_add_letter_spaces_cluster(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()),
            this->size(),
            cluster->startPos(),
            cluster->endPos(),
            space,
            &halfLs);
    fAdvance.fX += shift;
    cluster->space(shift);
    cluster->setHalfLetterSpacing(halfLs);
    return shift;
}

bool Run::isCursiveScript() const { return skia_rs_para_layout_run_is_cursive(this->fScript); }

void Run::shift(const Cluster* cluster, SkScalar offset) {
    skia_rs_para_layout_run_shift_cluster(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()),
            this->size(),
            cluster->startPos(),
            cluster->endPos(),
            offset);
}

void Run::extend(const Cluster* cluster, SkScalar offset) { this->addX(cluster->endPos(), offset); }

void Run::updateMetrics(InternalLineMetrics* endlineMetrics) {
    SkASSERT(isPlaceholder());
    auto placeholderStyle = this->placeholderStyle();
    SkiaRsParaLayoutLineMetrics lm = to_ffi_line_metrics(*endlineMetrics);
    auto res = skia_rs_para_layout_run_update_placeholder_metrics(
            static_cast<uint8_t>(placeholderStyle->fAlignment),
            static_cast<uint8_t>(placeholderStyle->fBaseline),
            placeholderStyle->fHeight,
            placeholderStyle->fBaselineOffset,
            fFontMetrics.fAscent,
            fFontMetrics.fDescent,
            fHeightMultiplier,
            fFont.getSize(),
            fUseHalfLeading,
            fBaselineShift,
            &lm);
    fFontMetrics.fAscent = res.ascent;
    fFontMetrics.fDescent = res.descent;
    fFontMetrics.fLeading = res.leading;
    fCorrectAscent = res.correct_ascent;
    fCorrectDescent = res.correct_descent;
    fCorrectLeading = res.correct_leading;
    endlineMetrics->add(this);
}

SkScalar Run::positionX(size_t pos) const {
    return skia_rs_para_layout_run_position_x(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()),
            this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()),
            pos);
}

SkScalar Run::calculateWidth(size_t start, size_t end, bool clip) const {
    SkASSERT(start <= end);
    return skia_rs_para_layout_run_calc_width(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()),
            this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()),
            start,
            end);
}

PlaceholderStyle* Run::placeholderStyle() const {
    if (isPlaceholder()) {
        return &fOwner->placeholders()[fPlaceholderIndex].fStyle;
    } else {
        return nullptr;
    }
}

bool Run::isResolved() const {
    return skia_rs_para_layout_run_is_resolved(this->glyphs().data(), this->size());
}

Cluster::Cluster(ParagraphImpl* owner,
                 RunIndex runIndex,
                 size_t start,
                 size_t end,
                 SkSpan<const char> text,
                 SkScalar width)
        : fRunIndex(runIndex)
        , fTextRange(text.begin() - owner->text().begin(), text.end() - owner->text().begin())
        , fStart(start)
        , fEnd(end)
        , fWidth(width)
        , fHalfLetterSpacing(0.0)
        , fIsIdeographic(false)
        , fIsSoftHyphen(false)
        , fIsZeroWidthDefaultIgnorable(false) {
    // Build an O(cluster width) stack buffer for properties covering [fTextRange.start..=fTextRange.end].
    const size_t w = fTextRange.width();
    const size_t propsLen = w + 1;
    AutoSTArray<16, uint32_t> props(SkToInt(propsLen));
    for (size_t k = 0; k < w; ++k) {
        const size_t i = fTextRange.start + k;
        uint32_t f = 0;
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kPartOfWhiteSpaceBreak)) {
            f |= SkUnicode::CodeUnitFlags::kPartOfWhiteSpaceBreak;
        }
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kPartOfIntraWordBreak)) {
            f |= SkUnicode::CodeUnitFlags::kPartOfIntraWordBreak;
        }
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kIdeographic)) {
            f |= SkUnicode::CodeUnitFlags::kIdeographic;
        }
        props[k] = f;
    }
    props[w] = owner->codeUnitHasProperty(fTextRange.end,
                                          SkUnicode::CodeUnitFlags::kHardLineBreakBefore)
                       ? SkUnicode::CodeUnitFlags::kHardLineBreakBefore
                       : 0;

    auto flags = skia_rs_para_layout_cluster_classify(
            reinterpret_cast<const uint8_t*>(text.data()),
            text.size(),
            {0, w},
            props.data(),
            propsLen);
    fIsWhiteSpaceBreak = flags.is_whitespace_break;
    fIsIntraWordBreak = flags.is_intra_word_break;
    fIsHardBreak = flags.is_hard_break;
    fIsIdeographic = flags.is_ideographic;
    fIsSoftHyphen = flags.is_soft_hyphen;
}

SkScalar Cluster::sizeToChar(ParagraphImpl* owner, TextIndex ch) const {
    if (ch <= fTextRange.start || ch >= fTextRange.end) {
        return 0;
    }
    const size_t w = fTextRange.width();
    AutoSTArray<16, uint32_t> props(SkToInt(w));
    for (size_t k = 0; k < w; ++k) {
        props[k] = owner->codeUnitHasProperty(fTextRange.start + k,
                                              SkUnicode::CodeUnitFlags::kGraphemeStart)
                           ? SkUnicode::CodeUnitFlags::kGraphemeStart
                           : 0;
    }
    struct LocalMeasureCtx {
        ParagraphImpl* owner;
        size_t base;
    } mctx = {owner, fTextRange.start};
    auto localMeasureCb = [](void* ctx, size_t runIndex, size_t start, size_t len) -> float {
        auto* mc = static_cast<LocalMeasureCtx*>(ctx);
        return measure_utf8_cb(mc->owner, runIndex, mc->base + start, len);
    };
    return skia_rs_para_layout_cluster_size_to_char(
            fRunIndex,
            reinterpret_cast<const uint8_t*>(owner->text().data() + fTextRange.start),
            w,
            props.data(),
            w,
            {0, w},
            fWidth,
            ch - fTextRange.start,
            localMeasureCb,
            &mctx);
}

SkScalar Cluster::sizeFromChar(ParagraphImpl* owner, TextIndex ch) const {
    if (ch < fTextRange.start || ch + 1 >= fTextRange.end) {
        return 0;
    }
    const size_t w = fTextRange.width();
    AutoSTArray<16, uint32_t> props(SkToInt(w));
    for (size_t k = 0; k < w; ++k) {
        props[k] = owner->codeUnitHasProperty(fTextRange.start + k,
                                              SkUnicode::CodeUnitFlags::kGraphemeStart)
                           ? SkUnicode::CodeUnitFlags::kGraphemeStart
                           : 0;
    }
    struct LocalMeasureCtx {
        ParagraphImpl* owner;
        size_t base;
    } mctx = {owner, fTextRange.start};
    auto localMeasureCb = [](void* ctx, size_t runIndex, size_t start, size_t len) -> float {
        auto* mc = static_cast<LocalMeasureCtx*>(ctx);
        return measure_utf8_cb(mc->owner, runIndex, mc->base + start, len);
    };
    return skia_rs_para_layout_cluster_size_from_char(
            fRunIndex,
            reinterpret_cast<const uint8_t*>(owner->text().data() + fTextRange.start),
            w,
            props.data(),
            w,
            {0, w},
            fWidth,
            ch - fTextRange.start,
            localMeasureCb,
            &mctx);
}

size_t Cluster::roundPos(SkScalar s) const {
    return skia_rs_para_layout_cluster_round_pos(s, fWidth, this->size());
}

SkScalar Cluster::trimmedWidth(ParagraphImpl* owner, size_t pos) const {
    auto& run = owner->run(fRunIndex);
    return skia_rs_para_layout_cluster_trimmed_width(
            run.positionX(pos), run.positionX(fStart), fWidth);
}

Run* Cluster::runOrNull(ParagraphImpl* owner) const {
    if (fRunIndex >= owner->runs().size()) {
        return nullptr;
    }
    return &owner->run(fRunIndex);
}

Run& Cluster::run(ParagraphImpl* owner) const {
    SkASSERT(fRunIndex < owner->runs().size());
    return owner->run(fRunIndex);
}

bool Cluster::isSoftBreak(const ParagraphImpl* owner) const {
    return owner->codeUnitHasProperty(fTextRange.end,
                                      SkUnicode::CodeUnitFlags::kSoftLineBreakBefore);
}

// ============================================================================
// 5. TextWrapper
// ============================================================================

void TextWrapper::lookAhead(SkScalar maxWidth,
                            Cluster* endOfClusters,
                            bool applyRoundingHack,
                            const SkString* softHyphen,
                            bool lineMayEllipsize) {
    reset();
    fEndLine.metrics().clean();
    fWords.startFrom(fParent, fEndLine.startCluster(), fEndLine.startPos());
    fClusters.startFrom(fParent, fEndLine.startCluster(), fEndLine.startPos());
    fClip.startFrom(fParent, fEndLine.startCluster(), fEndLine.startPos());

    Cluster* nextNonBreakingSpace = nullptr;
    bool softHyphenBreakTooWide = false;
    TextStretch wordsBeforeSoftHyphen;
    bool brokeForWidth = false;

    for (auto cluster = fEndLine.endCluster(); cluster < endOfClusters; ++cluster) {
        if (cluster->isHardBreak()) {
        } else if (SkScalar width = fWords.width() + (fClusters.width() + cluster->width());
                   skia_rs_para_layout_line_breaker_check(maxWidth, applyRoundingHack, width)) {
            if (cluster->isWhitespaceBreak()) {
                fClusters.extend(fParent, cluster);
                fMinIntrinsicWidth = std::max(fMinIntrinsicWidth, this->getClustersTrimmedWidth());
                fWords.extend(fClusters);
                softHyphenBreakTooWide = false;
                continue;
            } else if (cluster->run(fParent).isPlaceholder()) {
                if (!fClusters.empty()) {
                    fMinIntrinsicWidth =
                            std::max(fMinIntrinsicWidth, this->getClustersTrimmedWidth());
                    fWords.extend(fClusters);
                    softHyphenBreakTooWide = false;
                }
                if (cluster->width() > maxWidth && fWords.empty()) {
                    fClusters.extend(fParent, cluster);
                    fTooLongCluster = true;
                    fTooLongWord = true;
                }
                brokeForWidth = true;
                break;
            }

            SkScalar nextWordLength = fClusters.width();
            SkScalar nextShortWordLength = nextWordLength;
            SkScalar nextWordHyphenWidth = 0;
            auto addWidth = [maxWidth](SkScalar length, const Cluster* c) {
                return maxWidth == 0 ? std::max(length, c->width()) : length + c->width();
            };
            bool sameWord =
                    fWordEnd && fWords.empty() && cluster >= fWordFrom && cluster < fWordEnd;
            if (sameWord) {
                for (; fWordFrom < cluster; ++fWordFrom) {
                    fWordFromLength = addWidth(fWordFromLength, fWordFrom);
                }
                sameWord = nextWordLength <= fWordFromLength &&
                           addWidth(nextWordLength, cluster) > maxWidth;
            }
            if (sameWord) {
                nextWordLength = fWordLength;
            } else {
                fWordFrom = cluster;
                fWordFromLength = nextWordLength;
            }
            bool reusable = true;
            auto further = sameWord ? endOfClusters : cluster;
            for (; further != endOfClusters; ++further) {
                if (further->isHardBreak() || further->isWhitespaceBreak()) {
                    break;
                }
                if (further->isSoftBreak(fParent) && !further->isSoftHyphen()) {
                    break;
                }
                if (further->run(fParent).isPlaceholder()) {
                    break;
                }
                reusable &= !further->isIntraWordBreak() && further->width() >= 0;
                if (nextWordLength > 0 && nextWordLength <= maxWidth &&
                    further->isIntraWordBreak()) {
                    nextNonBreakingSpace = further;
                    nextShortWordLength = nextWordLength;
                }
                nextWordLength = addWidth(nextWordLength, further);
                if (maxWidth > 0 && further->isSoftBreak(fParent)) {
                    nextWordHyphenWidth = soft_hyphen_width_for_cluster(fParent, softHyphen, further);
                    break;
                }
            }
            if (!sameWord) {
                fWordEnd = reusable ? further : nullptr;
                fWordLength = nextWordLength;
            }
            if (nextWordLength > maxWidth) {
                if (nextNonBreakingSpace != nullptr) {
                    if (SkScalar shortLength = fWords.width() + nextShortWordLength;
                        !skia_rs_para_layout_line_breaker_check(
                                maxWidth, applyRoundingHack, shortLength)) {
                        fClusters = TextStretch(fParent,
                                                fClusters.startCluster(),
                                                nextNonBreakingSpace,
                                                fClusters.metrics().getForceStrut());
                        fMinIntrinsicWidth = std::max(fMinIntrinsicWidth, nextShortWordLength);
                        fWords.extend(fClusters);
                        softHyphenBreakTooWide = false;
                    } else {
                        fClusters.clean();
                    }
                    brokeForWidth = true;
                    break;
                }
                fMinIntrinsicWidth =
                        std::max(fMinIntrinsicWidth, nextWordLength + nextWordHyphenWidth);
                if (fClusters.endPos() - fClusters.startPos() > 1 || fWords.empty()) {
                    fTooLongWord = true;
                }
            } else {
                fMinIntrinsicWidth =
                        std::max(fMinIntrinsicWidth, nextWordLength + nextWordHyphenWidth);
            }
            if (cluster->width() > maxWidth && fWords.empty() && fClusters.empty()) {
                fClusters.extend(fParent, cluster);
                fTooLongCluster = true;
                fTooLongWord = true;
            }
            brokeForWidth = true;
            break;
        }

        if (cluster->run(fParent).isPlaceholder()) {
            if (!fClusters.empty()) {
                fMinIntrinsicWidth = std::max(fMinIntrinsicWidth, getClustersTrimmedWidth());
                fWords.extend(fClusters);
            }
            fMinIntrinsicWidth = std::max(fMinIntrinsicWidth, cluster->width());
            fWords.extend(fParent, cluster);
            softHyphenBreakTooWide = false;
        } else {
            fClusters.extend(fParent, cluster);
            if (fClusters.endOfWord(fParent)) {
                SkScalar hyphenWidth = soft_hyphen_width_for_cluster(fParent, softHyphen, cluster);
                fMinIntrinsicWidth =
                        std::max(fMinIntrinsicWidth, getClustersTrimmedWidth() + hyphenWidth);
                bool tooWide = hyphenWidth > 0 && !lineMayEllipsize && !fWords.empty() &&
                               skia_rs_para_layout_line_breaker_check(
                                       maxWidth,
                                       applyRoundingHack,
                                       fWords.width() + fClusters.width() + hyphenWidth);
                if (tooWide && !softHyphenBreakTooWide) {
                    wordsBeforeSoftHyphen = fWords;
                }
                softHyphenBreakTooWide = tooWide;
                fWords.extend(fClusters);
            }
        }
        if ((fHardLineBreak = cluster->isHardBreak())) {
            break;
        }
    }

    if (brokeForWidth && softHyphenBreakTooWide && !fTooLongWord) {
        fWords = wordsBeforeSoftHyphen;
        fClusters.clean();
    }
}

void TextWrapper::moveForward(bool hasEllipsis) {
    if (!fWords.empty()) {
        fEndLine.extend(fWords);
#ifdef SK_IGNORE_SKPARAGRAPH_ELLIPSIS_FIX
        if (!fTooLongWord || hasEllipsis) {
#else
        if (!fTooLongWord && !hasEllipsis) {
#endif
            return;
        }
    }
    if (!fClusters.empty()) {
        fEndLine.extend(fClusters);
        if (!fTooLongCluster) {
            return;
        }
    }
    if (!fClip.empty()) {
        fEndLine.metrics().add(fClip.metrics());
    }
}

void TextWrapper::trimEndSpaces(TextAlign align) {
    fEndLine.saveBreak();
    for (auto cluster = fEndLine.endCluster();
         cluster >= fEndLine.startCluster() && cluster->isWhitespaceBreak();
         --cluster) {
        fEndLine.trim(cluster);
    }
    fEndLine.trim(fParent);
}

SkScalar TextWrapper::getClustersTrimmedWidth() {
    SkScalar width = 0;
    bool trailingSpaces = true;
    for (auto cluster = fClusters.endCluster(); cluster >= fClusters.startCluster(); --cluster) {
        if (cluster->run(fParent).isPlaceholder()) {
            continue;
        }
        if (trailingSpaces) {
            if (!cluster->isWhitespaceBreak()) {
                width += cluster->trimmedWidth(fParent, cluster->endPos());
                trailingSpaces = false;
            }
            continue;
        }
        width += cluster->width();
    }
    return width;
}

std::tuple<Cluster*, size_t, SkScalar> TextWrapper::trimStartSpaces(Cluster* endOfClusters) {
    if (fHardLineBreak) {
        auto width = fEndLine.width();
        auto cluster = fEndLine.endCluster() + 1;
        while (cluster < fEndLine.breakCluster() && cluster->isWhitespaceBreak()) {
            width += cluster->width();
            ++cluster;
        }
        return std::make_tuple(fEndLine.breakCluster() + 1, 0, width);
    }

    auto width = fEndLine.widthWithGhostSpaces();
    auto cluster = fEndLine.breakCluster() + 1;
    while (cluster < endOfClusters && cluster->isWhitespaceBreak()) {
        width += cluster->width();
        ++cluster;
    }
    if (fEndLine.breakCluster()->isWhitespaceBreak() && fEndLine.breakCluster() < endOfClusters) {
        fEndLine.shiftBreak();
    }
    return std::make_tuple(cluster, 0, width);
}

void TextWrapper::breakTextIntoLines(ParagraphImpl* parent,
                                     SkScalar maxWidth,
                                     const AddLineToParagraph& addLine) {
    fParent = parent;
    fHeight = 0;
    fMinIntrinsicWidth = std::numeric_limits<SkScalar>::min();
    fMaxIntrinsicWidth = std::numeric_limits<SkScalar>::min();

    auto span = parent->clusters();
    if (span.empty()) {
        return;
    }

    auto runsSpan = parent->runs();
    std::vector<SkiaRsParaLayoutWrapRunInput> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        const PlaceholderStyle* ps = r.placeholderStyle();
        ffiRuns.push_back({
            r.isPlaceholder(),
            r.ascent() - r.baselineShift(),
            r.descent() - r.baselineShift(),
            r.leading(),
            r.correctAscent() - r.baselineShift(),
            r.correctDescent() - r.baselineShift(),
            r.correctLeading(),
            r.heightMultiplier(),
            r.font().getSize(),
            r.useHalfLeading(),
            r.baselineShift(),
            ps ? static_cast<uint8_t>(ps->fAlignment) : static_cast<uint8_t>(0),
            ps ? static_cast<uint8_t>(ps->fBaseline) : static_cast<uint8_t>(0),
            ps ? ps->fHeight : 0.0f,
            ps ? ps->fBaselineOffset : 0.0f,
        });
    }

    std::vector<SkiaRsParaLayoutWrapClusterInput> ffiClusters;
    ffiClusters.reserve(span.size());
    for (const auto& c : span) {
        float trimmedEnd = c.width();
        if (auto* r = c.runOrNull(parent); r != nullptr && !r->isPlaceholder()) {
            trimmedEnd = c.trimmedWidth(parent, c.endPos());
        }
        ffiClusters.push_back({
            c.runIndex(),
            to_ffi_range(c.textRange()),
            c.startPos(),
            c.endPos(),
            c.width(),
            trimmedEnd,
            c.isWhitespaceBreak(),
            c.isIntraWordBreak(),
            c.isHardBreak(),
            c.isSoftBreak(parent),
            c.isSoftHyphen(),
        });
    }

    const SkString* softHyphen = nullptr;
    if (parent->paragraphStyle().getRenderSoftHyphens() &&
        !parent->paragraphStyle().getSoftHyphenString().isEmpty()) {
        softHyphen = &parent->paragraphStyle().getSoftHyphenString();
    }

    struct ShyCtx {
        ParagraphImpl* owner;
        const SkString* softHyphen;
    } shyCtx = {parent, softHyphen};

    auto shyCb = [](void* ctx, size_t clusterIndex) -> float {
        auto* sc = static_cast<ShyCtx*>(ctx);
        return soft_hyphen_width_for_cluster(
                sc->owner, sc->softHyphen, &sc->owner->cluster(clusterIndex));
    };

    SkiaRsParaLayoutWrapConfig cfg = {
        maxWidth,
        parent->text().size(),
        parent->paragraphStyle().getMaxLines(),
        static_cast<uint8_t>(parent->paragraphStyle().effective_align()),
        parent->paragraphStyle().ellipsized(),
        softHyphen != nullptr,
        static_cast<uint32_t>(parent->paragraphStyle().getTextHeightBehavior()),
        parent->getApplyRoundingHack(),
        parent->strutEnabled(),
        parent->strutForceHeight(),
        SKIA_RS_LINE_METRICS_TO_FFI(parent->fStrutMetrics),
        SKIA_RS_LINE_METRICS_TO_FFI(parent->fEmptyMetrics),
#ifdef SK_IGNORE_SKPARAGRAPH_ELLIPSIS_FIX
        true,
#else
        false,
#endif
#ifdef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
        true,
#else
        false,
#endif
    };

    auto res = skia_rs_para_layout_wrap_lines(
            ffiRuns.data(), ffiRuns.size(), ffiClusters.data(), ffiClusters.size(), cfg, shyCb, &shyCtx);

    // Apply placeholder run metric updates via public Run::updateMetrics (which delegates to Rust).
    for (size_t i = 0; i < res.placeholder_updates_len; ++i) {
        const auto& upd = res.placeholder_updates_ptr[i];
        InternalLineMetrics tmp(0, upd.endline_delta_baselines, 0);
        parent->run(upd.run_index).updateMetrics(&tmp);
    }

    for (size_t i = 0; i < res.lines_len; ++i) {
        const auto& l = res.lines_ptr[i];
        addLine(from_ffi_range(l.text_excluding_spaces),
                from_ffi_range(l.text),
                from_ffi_range(l.text_including_newlines),
                from_ffi_range(l.clusters),
                from_ffi_range(l.clusters_with_ghosts),
                l.width_with_spaces,
                l.start_pos,
                l.end_pos,
                from_ffi_point(l.offset),
                from_ffi_point(l.advance),
                from_ffi_line_metrics(l.metrics),
                l.add_ellipsis);
        if (l.override_max_run_metrics) {
            parent->lines().back().setMaxRunMetrics(from_ffi_line_metrics(l.max_run_metrics));
        }
    }

    fHeight = res.height;
    fMinIntrinsicWidth = res.min_intrinsic_width;
    fMaxIntrinsicWidth = res.max_intrinsic_width;
    fExceededMaxLines = res.exceeded_max_lines;
    parent->fMaxWidthWithTrailingSpaces =
            std::max(parent->fMaxWidthWithTrailingSpaces, res.max_width_with_trailing_spaces);

    if (!parent->lines().empty()) {
        if (res.set_first_line_ascent_typographic) {
            parent->lines().front().setAscentStyle(LineMetricStyle::Typographic);
        }
        if (res.set_last_line_descent_typographic) {
            parent->lines().back().setDescentStyle(LineMetricStyle::Typographic);
        }
    }

    skia_rs_para_layout_free_wrap_result(res);
}

// ============================================================================
// 6. TextLine
// ============================================================================

namespace {

inline SkiaRsParaLayoutLineRunView empty_ffi_run_view() {
    SkiaRsParaLayoutLineRunView r{};
    return r;
}

}  // namespace

#define SKIA_RS_BUILD_LINE_VIEW(lineObj, outView)                                                  \
    SkiaRsParaLayoutTextLineView outView = {                                                       \
        to_ffi_range((lineObj).fBlockRange),                                                       \
        to_ffi_range((lineObj).fTextExcludingSpaces),                                              \
        to_ffi_range((lineObj).fText),                                                             \
        to_ffi_range((lineObj).fTextIncludingNewlines),                                            \
        to_ffi_range((lineObj).fClusterRange),                                                     \
        to_ffi_range((lineObj).fGhostClusterRange),                                                \
        (lineObj).fRunsInVisualOrder.data(),                                                       \
        static_cast<size_t>((lineObj).fRunsInVisualOrder.size()),                                  \
        to_ffi_point((lineObj).fAdvance),                                                          \
        to_ffi_point((lineObj).fOffset),                                                           \
        (lineObj).fShift,                                                                          \
        (lineObj).fWidthWithSpaces,                                                                \
        (lineObj).fEllipsis != nullptr,                                                            \
        (lineObj).fEllipsis != nullptr ? SKIA_RS_MAKE_LINE_RUN_VIEW(*(lineObj).fEllipsis)          \
                                       : empty_ffi_run_view(),                                     \
        (lineObj).fHyphen != nullptr,                                                              \
        (lineObj).fHyphen != nullptr ? SKIA_RS_MAKE_LINE_RUN_VIEW(*(lineObj).fHyphen)              \
                                     : empty_ffi_run_view(),                                       \
        SKIA_RS_LINE_METRICS_TO_FFI((lineObj).fSizes),                                             \
        SKIA_RS_LINE_METRICS_TO_FFI((lineObj).fMaxRunMetrics),                                     \
        static_cast<uint8_t>((lineObj).fAscentStyle),                                              \
        static_cast<uint8_t>((lineObj).fDescentStyle),                                             \
        (lineObj).isFirstLine(),                                                                   \
        (lineObj).isLastLine(),                                                                    \
        static_cast<uint8_t>((lineObj).fOwner->paragraphStyle().getTextDirection()),               \
        static_cast<uint8_t>((lineObj).fOwner->paragraphStyle().getTextAlign()),                   \
        (lineObj).fOwner->getApplyRoundingHack(),                                                  \
        (lineObj).fOwner->paragraphStyle().getStrutStyle().getStrutEnabled(),                      \
        (lineObj).fOwner->paragraphStyle().getStrutStyle().getFontSize(),                          \
        SKIA_RS_LINE_METRICS_TO_FFI((lineObj).fOwner->fStrutMetrics),                              \
        (lineObj).fOwner->widthWithTrailingSpaces(),                                               \
        (lineObj).fOwner->clusters().size(),                                                       \
    }

TextLine::TextLine(ParagraphImpl* owner,
                   SkVector offset,
                   SkVector advance,
                   BlockRange blocks,
                   TextRange textExcludingSpaces,
                   TextRange text,
                   TextRange textIncludingNewlines,
                   ClusterRange clusters,
                   ClusterRange clustersWithGhosts,
                   SkScalar widthWithSpaces,
                   InternalLineMetrics sizes)
        : fOwner(owner)
        , fBlockRange(blocks)
        , fTextExcludingSpaces(textExcludingSpaces)
        , fText(text)
        , fTextIncludingNewlines(textIncludingNewlines)
        , fClusterRange(clusters)
        , fGhostClusterRange(clustersWithGhosts)
        , fRunsInVisualOrder()
        , fAdvance(advance)
        , fOffset(offset)
        , fShift(0.0)
        , fWidthWithSpaces(widthWithSpaces)
        , fEllipsis(nullptr)
        , fSizes(sizes)
        , fHasBackground(false)
        , fHasShadows(false)
        , fHasDecorations(false)
        , fAscentStyle(LineMetricStyle::CSS)
        , fDescentStyle(LineMetricStyle::CSS)
        , fTextBlobCachePopulated(false) {
    auto& start = owner->cluster(fGhostClusterRange.start);
    auto& end = owner->cluster(fGhostClusterRange.end - 1);
    size_t numRuns = end.runIndex() - start.runIndex() + 1;

    this->updateStyleFlags();

    constexpr int kPreallocCount = 4;
    AutoSTArray<kPreallocCount, SkUnicode::BidiLevel> runLevels(numRuns);
    size_t runLevelsIndex = 0;
    for (auto runIndex = start.runIndex(); runIndex <= end.runIndex(); ++runIndex) {
        runLevels[runLevelsIndex++] = fOwner->run(runIndex).fBidiLevel;
    }
    SkASSERT(runLevelsIndex == numRuns);

    AutoSTArray<kPreallocCount, int32_t> logicalOrder(numRuns);
    fOwner->getUnicode()->reorderVisual(runLevels.data(), numRuns, logicalOrder.data());

    const size_t firstRunIdx = start.runIndex();
    AutoSTArray<4, SkiaRsParaLayoutLineRunView> ffiRuns(SkToInt(numRuns));
    for (size_t k = 0; k < numRuns; ++k) {
        ffiRuns[k] = SKIA_RS_MAKE_LINE_RUN_VIEW(fOwner->run(firstRunIdx + k));
    }
    const size_t clusterBase = fGhostClusterRange.start;
    const size_t numClusters = fGhostClusterRange.width();
    AutoSTArray<32, SkiaRsParaLayoutLineClusterView> ffiClusters(SkToInt(numClusters));
    for (size_t k = 0; k < numClusters; ++k) {
        ffiClusters[k] = to_ffi_line_cluster(fOwner->cluster(clusterBase + k));
    }

    auto initRes = skia_rs_para_layout_line_init(firstRunIdx,
                                                 clusterBase,
                                                 logicalOrder.data(),
                                                 numRuns,
                                                 ffiRuns.data(),
                                                 numRuns,
                                                 ffiClusters.data(),
                                                 numClusters,
                                                 to_ffi_range(fClusterRange),
                                                 to_ffi_range(fGhostClusterRange));
    for (size_t i = 0; i < initRes.runs_visual_len; ++i) {
        fRunsInVisualOrder.push_back(initRes.runs_visual_ptr[i]);
    }
    fMaxRunMetrics = from_ffi_line_metrics(initRes.max_run_metrics);
    fShift = initRes.shift;
    skia_rs_para_layout_free_line_init(initRes);
}

void TextLine::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    if (fHasBackground) {
        this->iterateThroughVisualRuns(
                false,
                [painter, x, y, this](const Run* run,
                                      SkScalar runOffsetInLine,
                                      TextRange textRange,
                                      SkScalar* runWidthInLine) {
                    *runWidthInLine = this->iterateThroughSingleRunByStyles(
                            TextAdjustment::GlyphCluster,
                            run,
                            runOffsetInLine,
                            textRange,
                            StyleType::kBackground,
                            [painter, x, y, this](TextRange tr,
                                                  const TextStyle& style,
                                                  const ClipContext& context) {
                                this->paintBackground(painter, x, y, tr, style, context);
                            });
                    return true;
                });
    }

    if (fHasShadows) {
        this->iterateThroughVisualRuns(
                false,
                [painter, x, y, this](const Run* run,
                                      SkScalar runOffsetInLine,
                                      TextRange textRange,
                                      SkScalar* runWidthInLine) {
                    *runWidthInLine = this->iterateThroughSingleRunByStyles(
                            TextAdjustment::GlyphCluster,
                            run,
                            runOffsetInLine,
                            textRange,
                            StyleType::kShadow,
                            [painter, x, y, this](TextRange tr,
                                                  const TextStyle& style,
                                                  const ClipContext& context) {
                                this->paintShadow(painter, x, y, tr, style, context);
                            });
                    return true;
                });
    }

    this->ensureTextBlobCachePopulated();

    for (auto& record : fTextBlobCache) {
        record.paint(painter, x, y);
    }

    if (fHasDecorations) {
        this->iterateThroughVisualRuns(
                false,
                [painter, x, y, this](const Run* run,
                                      SkScalar runOffsetInLine,
                                      TextRange textRange,
                                      SkScalar* runWidthInLine) {
                    *runWidthInLine = this->iterateThroughSingleRunByStyles(
                            TextAdjustment::GlyphCluster,
                            run,
                            runOffsetInLine,
                            textRange,
                            StyleType::kDecorations,
                            [painter, x, y, this](TextRange tr,
                                                  const TextStyle& style,
                                                  const ClipContext& context) {
                                this->paintDecorations(painter, x, y, tr, style, context);
                            });
                    return true;
                });
    }
}

void TextLine::ensureTextBlobCachePopulated() {
    if (fTextBlobCachePopulated) {
        return;
    }
    if (fBlockRange.width() == 1 && fRunsInVisualOrder.size() == 1 && fEllipsis == nullptr &&
        fHyphen == nullptr && fOwner->run(fRunsInVisualOrder[0]).placeholderStyle() == nullptr) {
        if (fClusterRange.width() == 0) {
            return;
        }
        const auto& style = fOwner->block(fBlockRange.start).fStyle;
        const auto& run = fOwner->run(fRunsInVisualOrder[0]);
        auto& start = fOwner->cluster(fClusterRange.start);
        auto& end = fOwner->cluster(fClusterRange.end - 1);
        SkASSERT(start.runIndex() == end.runIndex());

        SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
        SkiaRsParaLayoutLineRunView runView = SKIA_RS_MAKE_LINE_RUN_VIEW(run);
        auto ctxFfi = skia_rs_para_layout_line_fast_blob_ctx(
                &lineView, &runView, to_ffi_line_cluster(start), to_ffi_line_cluster(end));
        ClipContext context = {&run,
                               ctxFfi.pos,
                               ctxFfi.size,
                               ctxFfi.text_shift,
                               from_ffi_rect(ctxFfi.clip),
                               ctxFfi.excluded_trailing_spaces,
                               ctxFfi.clipping_needed};
        this->buildTextBlob(fTextExcludingSpaces, style, context);
    } else {
        this->iterateThroughVisualRuns(
                false,
                [this](const Run* run,
                       SkScalar runOffsetInLine,
                       TextRange textRange,
                       SkScalar* runWidthInLine) {
                    if (run->placeholderStyle() != nullptr) {
                        *runWidthInLine = run->advance().fX;
                        return true;
                    }
                    *runWidthInLine = this->iterateThroughSingleRunByStyles(
                            TextAdjustment::GlyphCluster,
                            run,
                            runOffsetInLine,
                            textRange,
                            StyleType::kForeground,
                            [this](TextRange tr,
                                   const TextStyle& style,
                                   const ClipContext& context) {
                                this->buildTextBlob(tr, style, context);
                            });
                    return true;
                });
    }
    fTextBlobCachePopulated = true;
}

void TextLine::format(TextAlign align, SkScalar maxWidth) {
    auto plan = skia_rs_para_layout_line_format_plan(
            static_cast<uint8_t>(align),
            maxWidth,
            this->width(),
            this->endsWithHardLineBreak(),
            static_cast<uint8_t>(fOwner->paragraphStyle().getTextDirection()));
    if (plan.action == 1) {
        fShift = plan.shift;
    } else if (plan.action == 2) {
        this->justify(maxWidth);
    }
}

void TextLine::scanStyles(StyleType styleType, const RunStyleVisitor& visitor) {
    if (this->empty()) {
        return;
    }
    this->iterateThroughVisualRuns(
            false,
            [this, visitor, styleType](
                    const Run* run, SkScalar runOffset, TextRange textRange, SkScalar* width) {
                *width = this->iterateThroughSingleRunByStyles(
                        TextAdjustment::GlyphCluster,
                        run,
                        runOffset,
                        textRange,
                        styleType,
                        [visitor](TextRange tr,
                                  const TextStyle& style,
                                  const ClipContext& context) {
                            visitor(tr, style, context);
                        });
                return true;
            });
}

SkRect TextLine::extendHeight(const ClipContext& context) const {
    return from_ffi_rect(skia_rs_para_layout_line_extend_height(
            to_ffi_rect(context.clip), this->fMaxRunMetrics.height(), this->height()));
}

void TextLine::buildTextBlob(TextRange textRange,
                             const TextStyle& style,
                             const ClipContext& context) {
    if (context.run->placeholderStyle() != nullptr) {
        return;
    }

    fTextBlobCache.emplace_back();
    TextBlobRecord& record = fTextBlobCache.back();

    if (style.hasForeground()) {
        record.fPaint = style.getForegroundPaintOrID();
    } else {
        std::get<SkPaint>(record.fPaint).setColor(style.getColor());
    }
    record.fVisitor_Run = context.run;
    record.fVisitor_Pos = context.pos;

    SkTextBlobBuilder builder;
    context.run->copyTo(builder, SkToU32(context.pos), context.size);
    record.fClippingNeeded = context.clippingNeeded;
    if (context.clippingNeeded) {
        record.fClipRect = extendHeight(context).makeOffset(this->offset());
    } else {
        record.fClipRect = context.clip.makeOffset(this->offset());
    }

    SkASSERT(nearlyEqual(context.run->baselineShift(), style.getBaselineShift()));
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift());
    record.fBlob = builder.make();
    if (record.fBlob != nullptr) {
        record.fBounds.joinPossiblyEmptyRect(record.fBlob->bounds());
    }

    record.fOffset = SkPoint::Make(this->offset().fX + context.fTextShift,
                                   this->offset().fY + correctedBaseline);
}

void TextLine::TextBlobRecord::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    if (fClippingNeeded) {
        painter->save();
        painter->clipRect(fClipRect.makeOffset(x, y));
    }
    painter->drawTextBlob(fBlob, x + fOffset.x(), y + fOffset.y(), fPaint);
    if (fClippingNeeded) {
        painter->restore();
    }
}

void TextLine::paintBackground(ParagraphPainter* painter,
                               SkScalar x,
                               SkScalar y,
                               TextRange textRange,
                               const TextStyle& style,
                               const ClipContext& context) const {
    if (style.hasBackground()) {
        painter->drawRect(context.clip.makeOffset(this->offset() + SkPoint::Make(x, y)),
                          style.getBackgroundPaintOrID());
    }
}

void TextLine::paintShadow(ParagraphPainter* painter,
                           SkScalar x,
                           SkScalar y,
                           TextRange textRange,
                           const TextStyle& style,
                           const ClipContext& context) const {
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift());

    for (TextShadow shadow : style.getShadows()) {
        if (!shadow.hasShadow()) continue;

        SkTextBlobBuilder builder;
        context.run->copyTo(builder, context.pos, context.size);

        if (context.clippingNeeded) {
            painter->save();
            SkRect clip = extendHeight(context);
            clip.offset(x, y);
            clip.offset(this->offset());
            painter->clipRect(clip);
        }
        auto blob = builder.make();
        painter->drawTextShadow(blob,
                                x + this->offset().fX + shadow.fOffset.x() + context.fTextShift,
                                y + this->offset().fY + shadow.fOffset.y() + correctedBaseline,
                                shadow.fColor,
                                SkDoubleToScalar(shadow.fBlurSigma));
        if (context.clippingNeeded) {
            painter->restore();
        }
    }
}

void TextLine::paintDecorations(ParagraphPainter* painter,
                                SkScalar x,
                                SkScalar y,
                                TextRange textRange,
                                const TextStyle& style,
                                const ClipContext& context) const {
    ParagraphPainterAutoRestore ppar(painter);
    painter->translate(x + this->offset().fX, y + this->offset().fY + style.getBaselineShift());
    Decorations decorations;
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift()) -
            style.getBaselineShift();
    decorations.paint(painter, style, context, correctedBaseline);
}

void TextLine::justify(SkScalar maxWidth) {
    size_t minRun = EMPTY_INDEX;
    size_t maxRun = 0;
    for (size_t r : fRunsInVisualOrder) {
        minRun = std::min(minRun, r);
        maxRun = std::max(maxRun, r);
    }
    const size_t runBase = fRunsInVisualOrder.empty() ? 0 : minRun;
    const size_t numRuns = fRunsInVisualOrder.empty() ? 0 : (maxRun - minRun + 1);
    AutoSTArray<4, SkiaRsParaLayoutLineRunView> ffiRuns(SkToInt(numRuns));
    for (size_t k = 0; k < numRuns; ++k) {
        ffiRuns[k] = SKIA_RS_MAKE_LINE_RUN_VIEW(fOwner->run(runBase + k));
    }
    const size_t clusterBase = fGhostClusterRange.start;
    const size_t numClusters = fGhostClusterRange.width();
    AutoSTArray<32, SkiaRsParaLayoutLineClusterView> ffiClusters(SkToInt(numClusters));
    for (size_t k = 0; k < numClusters; ++k) {
        ffiClusters[k] = to_ffi_line_cluster(fOwner->cluster(clusterBase + k));
    }

    auto res = skia_rs_para_layout_line_justify(
            maxWidth,
            fHyphen != nullptr ? fHyphen->advance().fX : 0.0f,
            this->fAdvance.fX,
            this->fWidthWithSpaces,
            static_cast<uint8_t>(fOwner->paragraphStyle().getTextDirection()),
            fRunsInVisualOrder.data(),
            static_cast<size_t>(fRunsInVisualOrder.size()),
            runBase,
            ffiRuns.data(),
            numRuns,
            clusterBase,
            ffiClusters.data(),
            numClusters,
            to_ffi_range(fClusterRange),
            to_ffi_range(fGhostClusterRange));

    if (res.has_new_shift) {
        fShift = res.new_shift;
    }
    if (res.did_justify) {
        for (size_t i = 0; i < res.ops_len; ++i) {
            const auto& op = res.ops_ptr[i];
            auto& run = fOwner->run(op.run_index);
            if (run.fJustificationShifts.empty()) {
                run.fJustificationShifts.reserve_exact(run.size() + 1);
                run.fJustificationShifts.push_back_n(run.size() + 1, {0, 0});
            }
            for (size_t pos = op.start_pos; pos < op.end_pos_inclusive_end; ++pos) {
                run.fJustificationShifts[pos] = {op.shift, op.prev_shift};
            }
        }
        this->fWidthWithSpaces = res.new_width_with_spaces;
        this->fAdvance.fX = res.new_advance_x;
    }

    skia_rs_para_layout_free_justify_result(res);
}

void TextLine::shiftCluster(const Cluster* cluster, SkScalar shift, SkScalar prevShift) {
    auto& run = cluster->run(fOwner);
    auto start = cluster->startPos();
    auto end = cluster->endPos();
    if (end == run.size()) {
        ++end;
    }
    if (run.fJustificationShifts.empty()) {
        run.fJustificationShifts.reserve_exact(run.size() + 1);
        run.fJustificationShifts.push_back_n(run.size() + 1, {0, 0});
    }
    for (size_t pos = start; pos < end; ++pos) {
        run.fJustificationShifts[pos] = {shift, prevShift};
    }
}

void TextLine::updateStyleFlags() {
    fHasBackground = false;
    fHasDecorations = false;
    fHasShadows = false;
    for (BlockIndex index = fBlockRange.start; index < fBlockRange.end; ++index) {
        auto b = fOwner->styles().begin() + index;
        if (b->fStyle.hasBackground()) {
            fHasBackground = true;
        }
        if (b->fStyle.getDecorationType() != TextDecoration::kNoDecoration) {
            fHasDecorations = true;
        }
        if (b->fStyle.getShadowNumber() > 0) {
            fHasShadows = true;
        }
    }
}

void TextLine::createEllipsis(SkScalar maxWidth, const SkString& ellipsis, bool) {
    const size_t clusterBase = fGhostClusterRange.start;
    const size_t numClusters = fGhostClusterRange.width();
    AutoSTArray<32, SkiaRsParaLayoutLineClusterView> ffiClusters(SkToInt(numClusters));
    for (size_t k = 0; k < numClusters; ++k) {
        ffiClusters[k] = to_ffi_line_cluster(fOwner->cluster(clusterBase + k));
    }

    struct EllCtx {
        TextLine* line;
        const SkString* ellipsis;
        size_t lastClusterIdx;
        std::unique_ptr<Run> lastEllipsisRun;
    } ellCtx = {this, &ellipsis, EMPTY_INDEX, nullptr};

    // Update blocks for hard-broken lines before shaping, matching original C++ order
#ifndef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
    bool hardBroken = fGhostClusterRange.width() > 0 &&
                      fOwner->cluster(fGhostClusterRange.end - 1).isHardBreak();
    if (hardBroken) {
        ClusterIndex lastIndex = fGhostClusterRange.end - 1;
        if (lastIndex > fClusterRange.end &&
            fOwner->text()[fOwner->cluster(lastIndex - 1).textRange().start] == '\r') {
            --lastIndex;
        }
        auto& last =
                fOwner->cluster(lastIndex > fGhostClusterRange.start ? lastIndex - 1 : lastIndex);
        fBlockRange =
                fOwner->findAllBlocks(TextRange(fTextExcludingSpaces.start, last.textRange().end));
        this->updateStyleFlags();
    }
#endif

    auto shapeCb = [](void* ctx, size_t clusterIndex) -> float {
        auto* ec = static_cast<EllCtx*>(ctx);
        auto& cluster = ec->line->fOwner->cluster(clusterIndex);
        ec->lastEllipsisRun = ec->line->shapeEllipsisOnce(*ec->ellipsis, &cluster);
        ec->lastClusterIdx = clusterIndex;
        return ec->lastEllipsisRun->advance().fX;
    };

    auto plan = skia_rs_para_layout_line_plan_ellipsis(
            maxWidth,
            fAdvance.fX,
            to_ffi_range(fClusterRange),
            to_ffi_range(fGhostClusterRange),
            to_ffi_range(fText),
            to_ffi_range(fTextIncludingNewlines),
            to_ffi_range(fTextExcludingSpaces),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            clusterBase,
            ffiClusters.data(),
            numClusters,
#ifdef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
            true,
#else
            false,
#endif
            shapeCb,
            &ellCtx);

    if (plan.found) {
        if (ellCtx.lastEllipsisRun && ellCtx.lastClusterIdx == plan.shaped_cluster_index) {
            fEllipsis = std::move(ellCtx.lastEllipsisRun);
        } else {
            auto& cluster = fOwner->cluster(plan.shaped_cluster_index);
            fEllipsis = this->shapeEllipsisOnce(ellipsis, &cluster);
        }
        fEllipsis->setOwner(fOwner);
        fEllipsis->fClusterStart = plan.ellipsis_cluster_start;
        fAdvance.fX = plan.new_advance_x;
        fClusterRange.end = plan.new_cluster_end;
        fGhostClusterRange.end = plan.new_ghost_cluster_end;
        fText.end = plan.new_text_end;
        fTextIncludingNewlines.end = plan.new_text_including_newlines_end;
        fTextExcludingSpaces.end = plan.new_text_excluding_spaces_end;
        if (plan.set_width_with_spaces_to_line_width) {
            fWidthWithSpaces = this->width();
        }
    } else {
        fClusterRange.end = fClusterRange.start;
        fGhostClusterRange.end = fClusterRange.start;
        fText.end = fText.start;
        fTextIncludingNewlines.end = fTextIncludingNewlines.start;
        fTextExcludingSpaces.end = fTextExcludingSpaces.start;
        fAdvance.fX = 0;
    }
}

void TextLine::createSoftHyphen() {
    const SkString& hyphenStr = fOwner->paragraphStyle().getSoftHyphenString();
    const bool lastIsShy =
            fClusterRange.width() > 0 && fOwner->cluster(fClusterRange.end - 1).isSoftHyphen();
    if (!skia_rs_para_layout_line_should_create_soft_hyphen(fEllipsis != nullptr,
                                                            to_ffi_range(fClusterRange),
                                                            to_ffi_range(fGhostClusterRange),
                                                            fTextIncludingNewlines.end,
                                                            fOwner->text().size(),
                                                            lastIsShy,
                                                            hyphenStr.isEmpty())) {
        return;
    }
    auto& lastCluster = fOwner->cluster(fClusterRange.end - 1);
    fHyphen = this->shapeEllipsis(hyphenStr, &lastCluster);
    if (fHyphen) {
        fHyphen->fClusterStart = lastCluster.textRange().start;
        fHyphen->fTextRange = TextRange(0, lastCluster.textRange().width());
    }
}

std::unique_ptr<Run> TextLine::shapeEllipsis(const SkString& ellipsis, const Cluster* cluster) {
    return ShapeString(fOwner, fBlockRange, ellipsis, cluster);
}

std::unique_ptr<Run> TextLine::shapeEllipsisOnce(const SkString& ellipsis, const Cluster* cluster) {
    const RunIndex runIndex = cluster->runIndex();
    const BlockIndex blockIndex = AffixBlock(fOwner, fBlockRange, cluster);
    for (const auto& shaped : fOwner->fShapedEllipses) {
        if (shaped.fRun == runIndex && shaped.fBlock == blockIndex) {
            return std::make_unique<Run>(shaped.fShaped);
        }
    }
    auto run = this->shapeEllipsis(ellipsis, cluster);
    fOwner->fShapedEllipses.push_back({runIndex, blockIndex, *run});
    return run;
}

BlockIndex TextLine::AffixBlock(ParagraphImpl* owner,
                                BlockRange blockRange,
                                const Cluster* cluster) {
    auto styles = owner->styles();
    std::vector<SkiaRsParaLayoutRange> blockRanges;
    blockRanges.reserve(styles.size());
    for (const auto& b : styles) {
        blockRanges.push_back(to_ffi_range(b.fRange));
    }
    return skia_rs_para_layout_line_affix_block(blockRanges.data(),
                                                blockRanges.size(),
                                                to_ffi_range(blockRange),
                                                to_ffi_range(cluster->textRange()),
                                                cluster->run(owner).leftToRight());
}

std::unique_ptr<Run> TextLine::ShapeString(ParagraphImpl* owner,
                                           BlockRange blockRange,
                                           const SkString& ellipsis,
                                           const Cluster* cluster) {
    class ShapeHandler final : public SkShaper::RunHandler {
    public:
        ShapeHandler(SkScalar lineHeight,
                     bool useHalfLeading,
                     SkScalar baselineShift,
                     const SkString& ellipsis)
                : fRun(nullptr)
                , fLineHeight(lineHeight)
                , fUseHalfLeading(useHalfLeading)
                , fBaselineShift(baselineShift)
                , fEllipsis(ellipsis) {}
        std::unique_ptr<Run> run() & { return std::move(fRun); }

    private:
        void beginLine() override {}
        void runInfo(const RunInfo&) override {}
        void commitRunInfo() override {}
        Buffer runBuffer(const RunInfo& info) override {
            SkASSERT(!fRun);
            fRun = std::make_unique<Run>(
                    nullptr, info, 0, fLineHeight, fUseHalfLeading, fBaselineShift, 0, 0);
            return fRun->newRunBuffer(&fBuffer, info.glyphCount);
        }
        void commitRunBuffer(const RunInfo& info) override {
            fRun->commit(fBuffer);
            fRun->fAdvance.fX = info.fAdvance.fX;
            fRun->fAdvance.fY = fRun->advance().fY;
            fRun->fPlaceholderIndex = std::numeric_limits<size_t>::max();
            fRun->fEllipsis = true;
        }
        void commitLine() override {}

        std::unique_ptr<Run> fRun;
        Run::ShapingBuffer fBuffer;
        SkScalar fLineHeight;
        bool fUseHalfLeading;
        SkScalar fBaselineShift;
        SkString fEllipsis;
    };

    const Run& run = cluster->run(owner);
    const BlockIndex blockIndex = AffixBlock(owner, blockRange, cluster);
    const TextStyle& textStyle = blockIndex == EMPTY_INDEX ? owner->paragraphStyle().getTextStyle()
                                                           : owner->block(blockIndex).fStyle;

    SkBidiIterator::Level bidiLevel = run.bidiLevel();
    if (sk_sp<SkUnicode> unicode = owner->getUnicode()) {
        const bool ltr = run.leftToRight();
        const auto runDir = ltr ? SkUnicode::TextDirection::kLTR : SkUnicode::TextDirection::kRTL;
        const auto otherDir = ltr ? SkUnicode::TextDirection::kRTL : SkUnicode::TextDirection::kLTR;
        const bool singleInRun = is_single_bidi_run(unicode.get(), ellipsis, runDir);
        const bool singleInOther =
                !singleInRun && is_single_bidi_run(unicode.get(), ellipsis, otherDir);
        bidiLevel = skia_rs_para_layout_line_choose_affix_bidi_level(
                run.bidiLevel(), singleInRun, singleInOther);
    }

    auto shaped = [&](sk_sp<SkTypeface> typeface, sk_sp<SkFontMgr> fallback) -> std::unique_ptr<Run> {
        ShapeHandler handler(
                run.heightMultiplier(), run.useHalfLeading(), run.baselineShift(), ellipsis);
        SkFont font(std::move(typeface), textStyle.getFontSize());
        font.setEdging(textStyle.getFontEdging());
        font.setHinting(textStyle.getFontHinting());
        font.setSubpixel(textStyle.getSubpixel());

        std::unique_ptr<SkShaper> shaper = SkShapers::HB::ShapeDontWrapOrReorder(
                owner->getUnicode(), fallback ? fallback : SkFontMgr::RefEmpty());

        const char* utf8 = ellipsis.c_str();
        size_t utf8Bytes = ellipsis.size();

        std::unique_ptr<SkShaper::BiDiRunIterator> bidi = SkShapers::unicode::BidiRunIterator(
                owner->getUnicode(), utf8, utf8Bytes, bidiLevel);
        SkASSERT(bidi);

        std::unique_ptr<SkShaper::LanguageRunIterator> language =
                SkShaper::MakeStdLanguageRunIterator(utf8, utf8Bytes);
        SkASSERT(language);

        std::unique_ptr<SkShaper::ScriptRunIterator> script =
                SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes);
        SkASSERT(script);

        std::unique_ptr<SkShaper::FontRunIterator> fontRuns = SkShaper::MakeFontMgrRunIterator(
                utf8, utf8Bytes, font, fallback ? fallback : SkFontMgr::RefEmpty());
        SkASSERT(fontRuns);

        shaper->shape({utf8, utf8Bytes}, *fontRuns, *bidi, *script, *language, {}, {}, &handler);
        auto ellipsisRun = handler.run();
        ellipsisRun->fTextRange = TextRange(0, ellipsis.size());
        ellipsisRun->fOwner = owner;
        return ellipsisRun;
    };

    auto ellipsisRun = shaped(run.fFont.refTypeface(), nullptr);
    if (ellipsisRun->isResolved()) {
        return ellipsisRun;
    }

    std::vector<sk_sp<SkTypeface>> typefaces = owner->fontCollection()->findTypefaces(
            textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getFontArguments());
    for (const auto& typeface : typefaces) {
        ellipsisRun = shaped(typeface, nullptr);
        if (ellipsisRun->isResolved()) {
            return ellipsisRun;
        }
    }

    if (owner->fontCollection()->fontFallbackEnabled()) {
        const char* ch = ellipsis.c_str();
        SkUnichar unicode = SkUTF::NextUTF8WithReplacement(&ch, ellipsis.c_str() + ellipsis.size());
        auto typeface = owner->fontCollection()->defaultFallback(unicode,
                                                                 textStyle.getFontFamilies(),
                                                                 textStyle.getFontStyle(),
                                                                 textStyle.getLocale(),
                                                                 textStyle.getFontArguments());
        if (typeface) {
            ellipsisRun = shaped(typeface, owner->fontCollection()->getFallbackManager());
            if (ellipsisRun->isResolved()) {
                return ellipsisRun;
            }
        }
    }
    return ellipsisRun;
}

TextLine::ClipContext TextLine::measureTextInsideOneRun(TextRange textRange,
                                                        const Run* run,
                                                        SkScalar runOffsetInLine,
                                                        SkScalar textOffsetInRunInLine,
                                                        bool includeGhostSpaces,
                                                        TextAdjustment textAdjustment) const {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    SkiaRsParaLayoutLineRunView runView = SKIA_RS_MAKE_LINE_RUN_VIEW(*run);
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    const bool isAffix = (run == fEllipsis.get() || run == fHyphen.get());
    auto res = skia_rs_para_layout_line_measure_run(
            &lineView,
            to_ffi_range(textRange),
            &runView,
            isAffix,
            runOffsetInLine,
            textOffsetInRunInLine,
            includeGhostSpaces,
            static_cast<uint32_t>(textAdjustment),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            fOwner);

    return {run,
            res.pos,
            res.size,
            res.text_shift,
            from_ffi_rect(res.clip),
            res.excluded_trailing_spaces,
            res.clipping_needed};
}

void TextLine::iterateThroughClustersInGlyphsOrder(bool reversed,
                                                   bool includeGhosts,
                                                   const ClustersVisitor& visitor) const {
    size_t minRun = EMPTY_INDEX;
    size_t maxRun = 0;
    for (size_t r : fRunsInVisualOrder) {
        minRun = std::min(minRun, r);
        maxRun = std::max(maxRun, r);
    }
    const size_t runBase = fRunsInVisualOrder.empty() ? 0 : minRun;
    const size_t numRuns = fRunsInVisualOrder.empty() ? 0 : (maxRun - minRun + 1);
    AutoSTArray<4, SkiaRsParaLayoutLineRunView> ffiRuns(SkToInt(numRuns));
    for (size_t k = 0; k < numRuns; ++k) {
        ffiRuns[k] = SKIA_RS_MAKE_LINE_RUN_VIEW(fOwner->run(runBase + k));
    }

    struct VisitCtx {
        ParagraphImpl* owner;
        const ClustersVisitor* visitor;
    } vctx = {fOwner, &visitor};

    auto visitCb = [](void* ctx, size_t clusterIndex, size_t seqIndex, bool ghost) -> bool {
        auto* vc = static_cast<VisitCtx*>(ctx);
        return (*vc->visitor)(&vc->owner->cluster(clusterIndex), seqIndex, ghost);
    };

    skia_rs_para_layout_line_iterate_clusters_order(
            fRunsInVisualOrder.data(),
            static_cast<size_t>(fRunsInVisualOrder.size()),
            runBase,
            ffiRuns.data(),
            numRuns,
            to_ffi_range(fClusterRange),
            to_ffi_range(fGhostClusterRange),
            reversed,
            includeGhosts,
            visitCb,
            &vctx);
}

SkScalar TextLine::iterateThroughSingleRunByStyles(TextAdjustment textAdjustment,
                                                   const Run* run,
                                                   SkScalar runOffset,
                                                   TextRange textRange,
                                                   StyleType styleType,
                                                   const RunStyleVisitor& visitor) const {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    SkiaRsParaLayoutLineRunView runView = SKIA_RS_MAKE_LINE_RUN_VIEW(*run);
    auto styles = fOwner->styles();
    std::vector<SkiaRsParaLayoutRange> blockRanges;
    blockRanges.reserve(styles.size());
    for (const auto& b : styles) {
        blockRanges.push_back(to_ffi_range(b.fRange));
    }
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    struct MatchCtx {
        ParagraphImpl* owner;
        StyleType styleType;
    } mctx = {fOwner, styleType};

    auto matchCb = [](void* ctx, size_t blockA, size_t blockB) -> bool {
        auto* mc = static_cast<MatchCtx*>(ctx);
        return mc->owner->block(blockA).fStyle.matchOneAttribute(mc->styleType,
                                                                 mc->owner->block(blockB).fStyle);
    };

    struct SegCtx {
        ParagraphImpl* owner;
        const Run* run;
        const RunStyleVisitor* visitor;
    } sctx = {fOwner, run, &visitor};

    auto segCb = [](void* ctx,
                    SkiaRsParaLayoutRange tr,
                    size_t blockIndex,
                    SkiaRsParaLayoutClipContext cc) {
        auto* sc = static_cast<SegCtx*>(ctx);
        ClipContext clipCtx = {sc->run,
                               cc.pos,
                               cc.size,
                               cc.text_shift,
                               from_ffi_rect(cc.clip),
                               cc.excluded_trailing_spaces,
                               cc.clipping_needed};
        if (blockIndex == EMPTY_INDEX) {
            (*sc->visitor)(from_ffi_range(tr), TextStyle(), clipCtx);
        } else {
            (*sc->visitor)(from_ffi_range(tr), sc->owner->block(blockIndex).fStyle, clipCtx);
        }
    };

    const bool isAffix = (run == fEllipsis.get() || run == fHyphen.get());
    return skia_rs_para_layout_line_iterate_run_by_styles(
            &lineView,
            static_cast<uint32_t>(textAdjustment),
            &runView,
            isAffix,
            runOffset,
            to_ffi_range(textRange),
            static_cast<uint32_t>(styleType),
            blockRanges.data(),
            blockRanges.size(),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            fOwner,
            matchCb,
            &mctx,
            segCb,
            &sctx);
}

void TextLine::iterateThroughVisualRuns(bool includingGhostSpaces,
                                        const RunVisitor& visitor) const {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    auto runsSpan = fOwner->runs();
    std::vector<SkiaRsParaLayoutLineRunView> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        ffiRuns.push_back(SKIA_RS_MAKE_LINE_RUN_VIEW(r));
    }
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    struct VisualCtx {
        const TextLine* line;
        const RunVisitor* visitor;
    } vctx = {this, &visitor};

    auto visitCb = [](void* ctx,
                      size_t runIndex,
                      uint8_t affixKind,
                      float runOffset,
                      SkiaRsParaLayoutRange tr,
                      float* outWidth) -> bool {
        auto* vc = static_cast<VisualCtx*>(ctx);
        const Run* run = nullptr;
        if (affixKind == 1) {
            run = vc->line->ellipsis();
        } else if (affixKind == 2) {
            run = vc->line->hyphen();
        } else {
            run = &vc->line->fOwner->run(runIndex);
        }
        return (*vc->visitor)(run, runOffset, from_ffi_range(tr), outWidth);
    };

    skia_rs_para_layout_line_iterate_visual_runs(
            &lineView,
            ffiRuns.data(),
            ffiRuns.size(),
            includingGhostSpaces,
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            fOwner,
            visitCb,
            &vctx);
}

SkVector TextLine::offset() const { return fOffset + SkVector::Make(fShift, 0); }

LineMetrics TextLine::getMetrics() const {
    LineMetrics result;
    SkASSERT(fOwner);

    fOwner->ensureUTF16Mapping();
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    const size_t lineNumber = static_cast<size_t>(this - fOwner->lines().data());
    auto sum = skia_rs_para_layout_line_metrics_summary(
            &lineView,
            lineNumber,
            endsWithHardLineBreak(),
            fOwner->fUTF16IndexForUTF8Index.data(),
            static_cast<size_t>(fOwner->fUTF16IndexForUTF8Index.size()));

    result.fStartIndex = sum.start_index;
    result.fEndExcludingWhitespaces = sum.end_excluding_whitespaces;
    result.fEndIndex = sum.end_index;
    result.fEndIncludingNewline = sum.end_including_newline;
    result.fHardBreak = sum.hard_break;
    result.fAscent = sum.ascent;
    result.fDescent = sum.descent;
    result.fUnscaledAscent = sum.unscaled_ascent;
    result.fHeight = sum.height;
    result.fWidth = sum.width;
    result.fLeft = sum.left;
    result.fBaseline = sum.baseline;
    result.fLineNumber = sum.line_number;

    this->iterateThroughVisualRuns(
            false,
            [this, &result](const Run* run,
                            SkScalar runOffsetInLine,
                            TextRange textRange,
                            SkScalar* runWidthInLine) {
                if (run->placeholderStyle() != nullptr) {
                    *runWidthInLine = run->advance().fX;
                    return true;
                }
                *runWidthInLine = this->iterateThroughSingleRunByStyles(
                        TextAdjustment::GlyphCluster,
                        run,
                        runOffsetInLine,
                        textRange,
                        StyleType::kForeground,
                        [&result, &run](TextRange tr,
                                        const TextStyle& style,
                                        const ClipContext& context) {
                            SkFontMetrics fontMetrics;
                            run->fFont.getMetrics(&fontMetrics);
                            StyleMetrics styleMetrics(&style, fontMetrics);
                            result.fLineMetrics.emplace(tr.start, styleMetrics);
                        });
                return true;
            });

    return result;
}

bool TextLine::isFirstLine() const { return this == &fOwner->lines().front(); }

bool TextLine::isLastLine() const { return this == &fOwner->lines().back(); }

bool TextLine::endsWithHardLineBreak() const {
    const bool lastHard = fGhostClusterRange.width() > 0 &&
                          fOwner->cluster(fGhostClusterRange.end - 1).isHardBreak();
    return skia_rs_para_layout_line_ends_with_hard_break(to_ffi_range(fGhostClusterRange),
                                                         lastHard,
                                                         fEllipsis != nullptr,
                                                         fOwner->clusters().size());
}

namespace {
struct SkiaRsGetRectsBatch {
    std::vector<SkiaRsParaLayoutTextLineView> lineViews;
    std::vector<SkiaRsParaLayoutRange> lineRanges;
    std::vector<const TextLine*> linePtrs;
};
thread_local SkiaRsGetRectsBatch* gGetRectsBatch = nullptr;
} // namespace

void TextLine::getRectsForRange(TextRange textRange0,
                                RectHeightStyle rectHeightStyle,
                                RectWidthStyle rectWidthStyle,
                                std::vector<TextBox>& boxes) const {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    if (gGetRectsBatch) {
        gGetRectsBatch->lineViews.push_back(lineView);
        gGetRectsBatch->lineRanges.push_back(to_ffi_range(textRange0));
        gGetRectsBatch->linePtrs.push_back(this);
        return;
    }
    auto runsSpan = fOwner->runs();
    std::vector<SkiaRsParaLayoutLineRunView> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        ffiRuns.push_back(SKIA_RS_MAKE_LINE_RUN_VIEW(r));
    }
    auto styles = fOwner->styles();
    std::vector<SkiaRsParaLayoutRange> blockRanges;
    blockRanges.reserve(styles.size());
    for (const auto& b : styles) {
        blockRanges.push_back(to_ffi_range(b.fRange));
    }
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    auto sameFontCb = [](void* ctx,
                         size_t runA,
                         bool aIsAffix,
                         size_t runB,
                         bool bIsAffix) -> bool {
        const TextLine* line = static_cast<const TextLine*>(ctx);
        const Run* ra = aIsAffix ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                 : &line->fOwner->run(runA);
        const Run* rb = bIsAffix ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                 : &line->fOwner->run(runB);
        return ra->font() == rb->font();
    };

    auto buf = skia_rs_para_layout_line_get_rects_for_range(
            &lineView,
            to_ffi_range(textRange0),
            static_cast<uint8_t>(rectHeightStyle),
            static_cast<uint8_t>(rectWidthStyle),
            ffiRuns.data(),
            ffiRuns.size(),
            blockRanges.data(),
            blockRanges.size(),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            fOwner,
            sameFontCb,
            const_cast<TextLine*>(this));

    for (size_t i = 0; i < buf.len; ++i) {
        boxes.emplace_back(from_ffi_rect(buf.ptr[i].rect),
                           static_cast<TextDirection>(buf.ptr[i].direction));
    }
    skia_rs_para_layout_free_text_box_buf(buf);
}

PositionWithAffinity TextLine::getGlyphPositionAtCoordinate(SkScalar dx) {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    auto runsSpan = fOwner->runs();
    std::vector<SkiaRsParaLayoutLineRunView> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        ffiRuns.push_back(SKIA_RS_MAKE_LINE_RUN_VIEW(r));
    }
    auto styles = fOwner->styles();
    std::vector<SkiaRsParaLayoutRange> blockRanges;
    blockRanges.reserve(styles.size());
    for (const auto& b : styles) {
        blockRanges.push_back(to_ffi_range(b.fRange));
    }
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    auto res = skia_rs_para_layout_line_get_glyph_pos(
            &lineView,
            dx,
            ffiRuns.data(),
            ffiRuns.size(),
            blockRanges.data(),
            blockRanges.size(),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            fOwner->fUTF16IndexForUTF8Index.data(),
            static_cast<size_t>(fOwner->fUTF16IndexForUTF8Index.size()),
            measure_utf8_cb,
            fOwner);
    return {res.position, static_cast<Affinity>(res.affinity)};
}

void TextLine::getRectsForPlaceholders(std::vector<TextBox>& boxes) {
    SKIA_RS_BUILD_LINE_VIEW(*this, lineView);
    auto runsSpan = fOwner->runs();
    std::vector<SkiaRsParaLayoutLineRunView> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        ffiRuns.push_back(SKIA_RS_MAKE_LINE_RUN_VIEW(r));
    }
    auto clustersSpan = fOwner->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    auto buf = skia_rs_para_layout_line_get_rects_for_placeholders(
            &lineView,
            ffiRuns.data(),
            ffiRuns.size(),
            reinterpret_cast<const uint8_t*>(fOwner->text().data()),
            fOwner->text().size(),
            reinterpret_cast<const uint32_t*>(fOwner->fCodeUnitProperties.data()),
            static_cast<size_t>(fOwner->fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fOwner->fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fOwner->fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            fOwner);

    for (size_t i = 0; i < buf.len; ++i) {
        boxes.emplace_back(from_ffi_rect(buf.ptr[i].rect),
                           static_cast<TextDirection>(buf.ptr[i].direction));
    }
    skia_rs_para_layout_free_text_box_buf(buf);
}

// ============================================================================
// 7. Paragraph & ParagraphImpl
// ============================================================================

TextRange operator*(const TextRange& a, const TextRange& b) {
    return from_ffi_range(skia_rs_para_layout_text_range_mul(to_ffi_range(a), to_ffi_range(b)));
}

Paragraph::Paragraph(ParagraphStyle style, sk_sp<FontCollection> fonts)
        : fFontCollection(std::move(fonts))
        , fParagraphStyle(std::move(style))
        , fAlphabeticBaseline(0)
        , fIdeographicBaseline(0)
        , fHeight(0)
        , fWidth(0)
        , fMaxIntrinsicWidth(0)
        , fMinIntrinsicWidth(0)
        , fLongestLine(0)
        , fExceededMaxLines(0) {
    SkASSERT(fFontCollection);
}

ParagraphImpl::ParagraphImpl(const SkString& text,
                             ParagraphStyle style,
                             TArray<Block> blocks,
                             TArray<Placeholder> placeholders,
                             sk_sp<FontCollection> fonts,
                             sk_sp<SkUnicode> unicode)
        : Paragraph(std::move(style), std::move(fonts))
        , fTextStyles(std::move(blocks))
        , fPlaceholders(std::move(placeholders))
        , fText(text)
        , fState(kUnknown)
        , fUnresolvedGlyphs(0)
        , fPicture(nullptr)
        , fStrutMetrics(false)
        , fOldWidth(0)
        , fOldHeight(0)
        , fUnicode(std::move(unicode))
        , fHasLineBreaks(false)
        , fHasWhitespacesInside(false)
        , fHasDefaultIgnorables(false)
        , fTrailingSpaces(0) {
    SkASSERT(fUnicode);
}

ParagraphImpl::ParagraphImpl(const std::u16string& utf16text,
                             ParagraphStyle style,
                             TArray<Block> blocks,
                             TArray<Placeholder> placeholders,
                             sk_sp<FontCollection> fonts,
                             sk_sp<SkUnicode> unicode)
        : ParagraphImpl(SkString(),
                        std::move(style),
                        std::move(blocks),
                        std::move(placeholders),
                        std::move(fonts),
                        std::move(unicode)) {
    SkASSERT(fUnicode);
    fText = SkUnicode::convertUtf16ToUtf8(utf16text);
}

ParagraphImpl::~ParagraphImpl() = default;

int32_t ParagraphImpl::unresolvedGlyphs() {
    if (fState < kShaped) {
        return -1;
    }
    return fUnresolvedGlyphs;
}

std::unordered_set<SkUnichar> ParagraphImpl::unresolvedCodepoints() {
    return fUnresolvedCodepoints ? *fUnresolvedCodepoints : std::unordered_set<SkUnichar>();
}

void ParagraphImpl::addUnresolvedCodepoints(TextRange textRange) {
    if (fUnresolvedCodepoints == nullptr) {
        fUnresolvedCodepoints = std::make_shared<std::unordered_set<SkUnichar>>();
    }
    SkASSERT(fUnresolvedCodepoints.use_count() == 1);
    fUnicode->forEachCodepoint(&fText[textRange.start],
                               textRange.width(),
                               [&](SkUnichar unichar, int32_t start, int32_t end, int32_t count) {
                                   fUnresolvedCodepoints->emplace(unichar);
                               });
}

void ParagraphImpl::layout(SkScalar rawWidth) {
    auto statePlan = skia_rs_para_layout_plan_layout_state(
            rawWidth,
            getApplyRoundingHack(),
            static_cast<uint32_t>(fState),
            static_cast<size_t>(fLines.size()),
            !fLines.empty() && fLines.front().ellipsis() != nullptr,
            fLongestLine,
            fOldWidth);
    const SkScalar floorWidth = statePlan.floor_width;
    if (statePlan.has_set_width) {
        fWidth = statePlan.set_width;
    }
    fState = static_cast<InternalState>(statePlan.new_state);

    if (fState < kShaped) {
        this->fShapedEllipses.clear();
        if (!fFontCollection->getParagraphCache()->findParagraph(this)) {
            if (fState < kIndexed) {
                if (this->computeCodeUnitProperties()) {
                    fState = kIndexed;
                }
            }
            this->fRuns.clear();
            this->fClusters.clear();
            this->fClustersIndexFromCodeUnit.clear();
            this->fClustersIndexFromCodeUnit.push_back_n(fText.size() + 1, EMPTY_INDEX);
            if (!this->shapeTextIntoEndlessLine()) {
                this->resetContext();
                this->resolveStrut();
                this->computeEmptyMetrics();
                this->fLines.clear();

                auto emptyRes = skia_rs_para_layout_empty_layout_result(
                        floorWidth,
                        SKIA_RS_LINE_METRICS_TO_FFI(fEmptyMetrics),
                        SKIA_RS_LINE_METRICS_TO_FFI(fStrutMetrics),
                        fParagraphStyle.getStrutStyle().getStrutEnabled(),
                        fParagraphStyle.getStrutStyle().getForceStrutHeight());
                fWidth = emptyRes.width;
                fHeight = emptyRes.height;
                fAlphabeticBaseline = emptyRes.alphabetic_baseline;
                fIdeographicBaseline = emptyRes.ideographic_baseline;
                fLongestLine = emptyRes.longest_line;
                fMinIntrinsicWidth = 0;
                fMaxIntrinsicWidth = 0;
                this->fOldWidth = floorWidth;
                this->fOldHeight = this->fHeight;
                return;
            } else {
                fFontCollection->getParagraphCache()->updateParagraph(this);
            }
        }
        fState = kShaped;
    }

    if (fState == kShaped) {
        this->resetContext();
        this->resolveStrut();
        this->computeEmptyMetrics();
        this->fLines.clear();
        this->breakShapedTextIntoLines(floorWidth);
        fState = kLineBroken;
    }

    if (fState == kLineBroken) {
        this->resetShifts();
        this->formatLines(fWidth);
        fState = kFormatted;
    }

    this->fOldWidth = floorWidth;
    this->fOldHeight = this->fHeight;

    skia_rs_para_layout_finalize_intrinsic_widths(&fMinIntrinsicWidth,
                                                  &fMaxIntrinsicWidth,
                                                  getApplyRoundingHack(),
                                                  fParagraphStyle.getMaxLines(),
                                                  fParagraphStyle.unlimited_lines(),
                                                  fParagraphStyle.ellipsized());
}

void ParagraphImpl::paint(SkCanvas* canvas, SkScalar x, SkScalar y) {
    CanvasParagraphPainter painter(canvas);
    paint(&painter, x, y);
}

void ParagraphImpl::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    for (auto& line : fLines) {
        line.paint(painter, x, y);
    }
}

void ParagraphImpl::resetContext() {
    fAlphabeticBaseline = 0;
    fHeight = 0;
    fWidth = 0;
    fIdeographicBaseline = 0;
    fMaxIntrinsicWidth = 0;
    fMinIntrinsicWidth = 0;
    fLongestLine = 0;
    fMaxWidthWithTrailingSpaces = 0;
    fExceededMaxLines = false;
}

bool ParagraphImpl::computeCodeUnitProperties() {
    if (nullptr == fUnicode) {
        return false;
    }

    auto textDirection = fParagraphStyle.getTextDirection() == TextDirection::kLtr
                                 ? SkUnicode::TextDirection::kLTR
                                 : SkUnicode::TextDirection::kRTL;
    if (!fUnicode->getBidiRegions(fText.c_str(), fText.size(), textDirection, &fBidiRegions)) {
        return false;
    }

    if (!fUnicode->computeCodeUnitFlags(&fText[0],
                                        fText.size(),
                                        this->paragraphStyle().getReplaceTabCharacters(),
                                        &fCodeUnitProperties)) {
        return false;
    }

    auto scan = skia_rs_para_layout_scan_code_unit_props(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            fText.size());
    fTrailingSpaces = scan.trailing_spaces;
    if (scan.has_line_breaks) {
        fHasLineBreaks = true;
    }
    if (scan.has_whitespaces_inside) {
        fHasWhitespacesInside = true;
    }
    if (scan.has_default_ignorables) {
        fHasDefaultIgnorables = true;
    }
    return true;
}

void ParagraphImpl::applySpacingAndBuildClusterTable() {
    std::vector<SkiaRsParaLayoutSpacingBlock> ffiBlocks;
    ffiBlocks.reserve(fTextStyles.size());
    for (const auto& block : fTextStyles) {
        ffiBlocks.push_back({
            to_ffi_range(block.fRange),
            block.fStyle.getLetterSpacing(),
            block.fStyle.getWordSpacing(),
        });
    }

    auto mode = skia_rs_para_layout_classify_spacing(
            ffiBlocks.data(),
            ffiBlocks.size(),
            fText.size(),
            static_cast<size_t>(fRuns.size()),
            fHasWhitespacesInside,
            fParagraphStyle.getLetterSpacingByCSSSpec(),
            fHasDefaultIgnorables);

    if (mode.mode == 0) {
        this->buildClusterTable();
        return;
    }

    if (mode.mode == 1) {
        auto& run = fRuns[0];
        if (!run.isCursiveScript()) {
            run.addLetterSpacesEvenly(mode.letter_spacing);
        }
        this->buildClusterTable();
        for (auto& cluster : fClusters) {
            cluster.setHalfLetterSpacing(mode.letter_spacing / 2);
        }
        return;
    }

    // Complex case
    this->buildClusterTable();

    std::vector<SkiaRsParaLayoutSpacingRunMut> ffiRuns;
    ffiRuns.reserve(fRuns.size());
    for (auto& run : fRuns) {
        ffiRuns.push_back({
            run.isPlaceholder(),
            run.leftToRight(),
            run.isCursiveScript(),
            run.size(),
            to_ffi_range(run.clusterRange()),
            run.fAdvance.fX,
            reinterpret_cast<SkiaRsParaLayoutPoint*>(run.fGlyphData->positions()),
            run.size() + 1,
        });
    }

    std::vector<SkiaRsParaLayoutSpacingClusterMut> ffiClusters;
    ffiClusters.reserve(fClusters.size());
    for (const auto& c : fClusters) {
        ffiClusters.push_back({
            c.fRunIndex,
            to_ffi_range(c.fTextRange),
            c.fStart,
            c.fEnd,
            c.fWidth,
            c.fHalfLetterSpacing,
            c.fIsWhiteSpaceBreak,
            c.isSoftBreak(this),
            c.fIsZeroWidthDefaultIgnorable,
        });
    }

    skia_rs_para_layout_apply_complex_spacing(ffiRuns.data(),
                                              ffiRuns.size(),
                                              ffiClusters.data(),
                                              ffiClusters.size(),
                                              ffiBlocks.data(),
                                              ffiBlocks.size(),
                                              fParagraphStyle.getLetterSpacingByCSSSpec());

    for (size_t i = 0; i < ffiRuns.size(); ++i) {
        fRuns[i].fAdvance.fX = ffiRuns[i].advance_x;
    }
    for (size_t i = 0; i < ffiClusters.size(); ++i) {
        fClusters[i].fWidth = ffiClusters[i].width;
        fClusters[i].fHalfLetterSpacing = ffiClusters[i].half_letter_spacing;
    }
}

void ParagraphImpl::buildClusterTable() {
    std::vector<SkiaRsParaLayoutBuildRunInput> ffiRuns;
    ffiRuns.reserve(fRuns.size());
    for (const auto& run : fRuns) {
        ffiRuns.push_back({
            run.index(),
            run.isPlaceholder(),
            run.leftToRight(),
            run.size(),
            to_ffi_range(run.textRange()),
            run.fUtf8Range.begin(),
            run.fUtf8Range.end(),
            run.fClusterStart,
            run.advance().fX,
            run.fGlyphData->clusterIndexes(),
            run.size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(run.fGlyphData->positions()),
            run.size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(run.fJustificationShifts.data()),
            static_cast<size_t>(run.fJustificationShifts.size()),
        });
    }

    auto isIgnorableCb = [](void* ctx, int32_t u) -> bool {
        return static_cast<SkUnicode*>(ctx)->isDefaultIgnorable(static_cast<SkUnichar>(u));
    };

    auto res = skia_rs_para_layout_build_cluster_table(
            reinterpret_cast<const uint8_t*>(fText.c_str()),
            fText.size(),
            ffiRuns.data(),
            ffiRuns.size(),
            reinterpret_cast<uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            isIgnorableCb,
            fUnicode.get());

    fClusters.reserve_exact(fClusters.size() + SkToInt(res.clusters_len));
    for (size_t i = 0; i < res.clusters_len; ++i) {
        const auto& bc = res.clusters_ptr[i];
        SkSpan<const char> slice(fText.c_str() + bc.text_range.start,
                                 bc.text_range.end - bc.text_range.start);
        fClusters.emplace_back(this, bc.run_index, bc.start_pos, bc.end_pos, slice, bc.width);
        auto& dst = fClusters.back();
        dst.fHalfLetterSpacing = bc.half_letter_spacing;
        dst.fIsWhiteSpaceBreak = bc.is_whitespace_break;
        dst.fIsIntraWordBreak = bc.is_intra_word_break;
        dst.fIsHardBreak = bc.is_hard_break;
        dst.fIsIdeographic = bc.is_ideographic;
        dst.fIsSoftHyphen = bc.is_soft_hyphen;
        dst.fIsZeroWidthDefaultIgnorable = bc.is_zero_width_default_ignorable;
    }

    for (size_t i = 0; i < res.run_ranges_len; ++i) {
        fRuns[i].setClusterRange(res.run_ranges_ptr[i].start, res.run_ranges_ptr[i].end);
    }

    fClustersIndexFromCodeUnit.resize(SkToInt(res.c_from_cu_len));
    memcpy(fClustersIndexFromCodeUnit.data(), res.c_from_cu_ptr, res.c_from_cu_len * sizeof(size_t));

    fMaxIntrinsicWidth += res.max_intrinsic_width_delta;
    skia_rs_para_layout_free_build_clusters(res);
}

bool ParagraphImpl::shapeTextIntoEndlessLine() {
    if (fText.size() == 0) {
        return false;
    }

    fUnresolvedCodepoints.reset();
    fFontSwitches.clear();

    OneLineShaper oneLineShaper(this);
    auto result = oneLineShaper.shape();
    fUnresolvedGlyphs = oneLineShaper.unresolvedGlyphs();
    fRuns.shrink_to_fit();

    this->applySpacingAndBuildClusterTable();
    return result;
}

void ParagraphImpl::breakShapedTextIntoLines(SkScalar maxWidth) {
    if (!fHasLineBreaks && !fHasWhitespacesInside && fPlaceholders.size() == 1 &&
        fRuns.size() == 1 && fRuns[0].fAdvance.fX <= maxWidth) {
        auto& run = this->fRuns[0];
        AutoSTArray<32, float> clusterWidths(fClusters.size());
        AutoSTArray<32, bool> wsArr(fClusters.size());
        for (int i = 0; i < fClusters.size(); ++i) {
            clusterWidths[i] = fClusters[i].width();
            wsArr[i] = fClusters[i].isWhitespaceBreak();
        }

        auto fp = skia_rs_para_layout_single_run_fast_path(
                fText.size(),
                fTrailingSpaces,
                run.advance().fX,
                run.fFontMetrics.fAscent,
                run.fFontMetrics.fDescent,
                run.fFontMetrics.fLeading,
                run.fCorrectAscent,
                run.fCorrectDescent,
                run.fCorrectLeading,
                run.fBaselineShift,
                static_cast<uint32_t>(fParagraphStyle.getTextHeightBehavior()),
                this->strutEnabled(),
                this->strutForceHeight(),
                SKIA_RS_LINE_METRICS_TO_FFI(fStrutMetrics),
                clusterWidths.data(),
                wsArr.data(),
                clusterWidths.size());

        this->addLine(SkPoint::Make(0, 0),
                      from_ffi_point(fp.advance),
                      from_ffi_range(fp.text_excluding_spaces),
                      from_ffi_range(fp.text_range),
                      from_ffi_range(fp.text_range),
                      from_ffi_range(fp.cluster_range),
                      from_ffi_range(fp.cluster_range_with_ghosts),
                      fp.width_with_spaces,
                      from_ffi_line_metrics(fp.metrics));

        fLongestLine = fp.longest_line;
        fHeight = fp.advance.y;
        fWidth = maxWidth;
        fMaxIntrinsicWidth = fp.max_intrinsic_width;
        fMinIntrinsicWidth = fp.min_intrinsic_width;
        fAlphabeticBaseline = fLines.empty() ? fEmptyMetrics.alphabeticBaseline()
                                             : fLines.front().alphabeticBaseline();
        fIdeographicBaseline = fLines.empty() ? fEmptyMetrics.ideographicBaseline()
                                              : fLines.front().ideographicBaseline();
        fExceededMaxLines = false;
        return;
    }

    TextWrapper textWrapper;
    textWrapper.breakTextIntoLines(
            this,
            maxWidth,
            [&](TextRange textExcludingSpaces,
                TextRange text,
                TextRange textWithNewlines,
                ClusterRange clusters,
                ClusterRange clustersWithGhosts,
                SkScalar widthWithSpaces,
                size_t startPos,
                size_t endPos,
                SkVector offset,
                SkVector advance,
                InternalLineMetrics metrics,
                bool addEllipsis) {
                auto& line = this->addLine(offset,
                                           advance,
                                           textExcludingSpaces,
                                           text,
                                           textWithNewlines,
                                           clusters,
                                           clustersWithGhosts,
                                           widthWithSpaces,
                                           metrics);
                if (addEllipsis) {
                    line.createEllipsis(maxWidth, this->getEllipsis(), true);
                }
                if (this->paragraphStyle().getRenderSoftHyphens()) {
                    line.createSoftHyphen();
                }
                fLongestLine = std::max(fLongestLine,
                                        nearlyZero(line.width()) ? widthWithSpaces : line.width());
            });

    fHeight = textWrapper.height();
    fWidth = maxWidth;
    fMaxIntrinsicWidth = textWrapper.maxIntrinsicWidth();
    fMinIntrinsicWidth = textWrapper.minIntrinsicWidth();
    fAlphabeticBaseline = fLines.empty() ? fEmptyMetrics.alphabeticBaseline()
                                         : fLines.front().alphabeticBaseline();
    fIdeographicBaseline = fLines.empty() ? fEmptyMetrics.ideographicBaseline()
                                          : fLines.front().ideographicBaseline();
    fExceededMaxLines = textWrapper.exceededMaxLines();
}

void ParagraphImpl::formatLines(SkScalar maxWidth) {
    auto effectiveAlign = fParagraphStyle.effective_align();
    if (skia_rs_para_layout_format_lines_should_clear(
                maxWidth,
                static_cast<uint8_t>(effectiveAlign),
                static_cast<uint8_t>(fParagraphStyle.getTextDirection()))) {
        fLines.clear();
        return;
    }
    for (auto& line : fLines) {
        line.format(effectiveAlign, maxWidth);
    }
}

void ParagraphImpl::resolveStrut() {
    auto strutStyle = this->paragraphStyle().getStrutStyle();
    if (!strutStyle.getStrutEnabled() || strutStyle.getFontSize() < 0) {
        return;
    }

    std::vector<sk_sp<SkTypeface>> typefaces = fFontCollection->findTypefaces(
            strutStyle.getFontFamilies(), strutStyle.getFontStyle(), std::nullopt);
    if (typefaces.empty()) {
        SkDEBUGF("Could not resolve strut font\n");
        return;
    }

    SkFont font(typefaces.front(), strutStyle.getFontSize());
    SkFontMetrics metrics;
    font.getMetrics(&metrics);

    auto res = skia_rs_para_layout_resolve_strut(metrics.fAscent,
                                                 metrics.fDescent,
                                                 metrics.fLeading,
                                                 strutStyle.getFontSize(),
                                                 strutStyle.getHeight(),
                                                 strutStyle.getLeading(),
                                                 strutStyle.getHeightOverride(),
                                                 strutStyle.getHalfLeading(),
                                                 strutStyle.getForceStrutHeight());
    fStrutMetrics = from_ffi_line_metrics(res);
}

BlockRange ParagraphImpl::findAllBlocks(TextRange textRange) {
    std::vector<SkiaRsParaLayoutRange> ranges;
    ranges.reserve(fTextStyles.size());
    for (const auto& b : fTextStyles) {
        ranges.push_back(to_ffi_range(b.fRange));
    }
    return from_ffi_range(skia_rs_para_layout_find_all_blocks(
            ranges.data(), ranges.size(), to_ffi_range(textRange)));
}

TextLine& ParagraphImpl::addLine(SkVector offset,
                                 SkVector advance,
                                 TextRange textExcludingSpaces,
                                 TextRange text,
                                 TextRange textIncludingNewLines,
                                 ClusterRange clusters,
                                 ClusterRange clustersWithGhosts,
                                 SkScalar widthWithSpaces,
                                 InternalLineMetrics sizes) {
    auto blocks = findAllBlocks(textExcludingSpaces);
    return fLines.emplace_back(this,
                               offset,
                               advance,
                               blocks,
                               textExcludingSpaces,
                               text,
                               textIncludingNewLines,
                               clusters,
                               clustersWithGhosts,
                               widthWithSpaces,
                               sizes);
}

std::vector<TextBox> ParagraphImpl::getRectsForRange(unsigned start,
                                                     unsigned end,
                                                     RectHeightStyle rectHeightStyle,
                                                     RectWidthStyle rectWidthStyle) {
    std::vector<TextBox> results;
    if (fText.isEmpty()) {
        if (start == 0 && end > 0) {
            results.emplace_back(SkRect::MakeXYWH(0, 0, 0, fHeight),
                                 fParagraphStyle.getTextDirection());
        }
        return results;
    }

    this->ensureUTF16Mapping();

    SkiaRsParaLayoutRange mapped{};
    if (!skia_rs_para_layout_map_utf16_range_for_rects(
                start,
                end,
                fText.size(),
                fUTF8IndexForUTF16Index.data(),
                static_cast<size_t>(fUTF8IndexForUTF16Index.size()),
                reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
                static_cast<size_t>(fCodeUnitProperties.size()),
                &mapped)) {
        return results;
    }

    TextRange text = from_ffi_range(mapped);
    SkiaRsGetRectsBatch batch;
    {
        SkiaRsGetRectsBatch* prev = gGetRectsBatch;
        gGetRectsBatch = &batch;
        for (auto& line : fLines) {
            auto lineText = line.textWithNewlines();
            auto intersect = lineText * text;
            if (intersect.empty() && lineText.start != text.start) {
                continue;
            }
            line.getRectsForRange(intersect, rectHeightStyle, rectWidthStyle, results);
        }
        gGetRectsBatch = prev;
    }
    if (batch.lineViews.empty()) {
        return results;
    }

    auto runsSpan = this->runs();
    std::vector<SkiaRsParaLayoutLineRunView> ffiRuns;
    ffiRuns.reserve(runsSpan.size());
    for (const auto& r : runsSpan) {
        ffiRuns.push_back(SKIA_RS_MAKE_LINE_RUN_VIEW(r));
    }
    auto styles = this->styles();
    std::vector<SkiaRsParaLayoutRange> blockRanges;
    blockRanges.reserve(styles.size());
    for (const auto& b : styles) {
        blockRanges.push_back(to_ffi_range(b.fRange));
    }
    auto clustersSpan = this->clusters();
    std::vector<SkiaRsParaLayoutLineClusterView> ffiClusters;
    ffiClusters.reserve(clustersSpan.size());
    for (const auto& c : clustersSpan) {
        ffiClusters.push_back(to_ffi_line_cluster(c));
    }

    struct SameFontCtx {
        ParagraphImpl* owner;
        const std::vector<const TextLine*>* ptrs;
    };
    SameFontCtx sfCtx{this, &batch.linePtrs};
    auto sameFontCb = [](void* ctx,
                         size_t lineIdx,
                         size_t runA,
                         bool aIsAffix,
                         size_t runB,
                         bool bIsAffix) -> bool {
        const auto* c = static_cast<const SameFontCtx*>(ctx);
        const TextLine* line = (*c->ptrs)[lineIdx];
        const Run* ra = aIsAffix ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                 : &c->owner->run(runA);
        const Run* rb = bIsAffix ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                 : &c->owner->run(runB);
        return ra->font() == rb->font();
    };

    auto buf = skia_rs_para_layout_lines_get_rects_for_range(
            batch.lineViews.data(),
            batch.lineRanges.data(),
            batch.lineViews.size(),
            static_cast<uint8_t>(rectHeightStyle),
            static_cast<uint8_t>(rectWidthStyle),
            ffiRuns.data(),
            ffiRuns.size(),
            blockRanges.data(),
            blockRanges.size(),
            reinterpret_cast<const uint8_t*>(this->text().data()),
            this->text().size(),
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            ffiClusters.data(),
            ffiClusters.size(),
            fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fClustersIndexFromCodeUnit.size()),
            measure_utf8_cb,
            this,
            sameFontCb,
            &sfCtx);

    results.reserve(buf.len);
    for (size_t i = 0; i < buf.len; ++i) {
        results.emplace_back(from_ffi_rect(buf.ptr[i].rect),
                             static_cast<TextDirection>(buf.ptr[i].direction));
    }
    skia_rs_para_layout_free_text_box_buf(buf);
    return results;
}

std::vector<TextBox> ParagraphImpl::getRectsForPlaceholders() {
    std::vector<TextBox> boxes;
    if (fText.isEmpty()) {
        return boxes;
    }
    if (fPlaceholders.size() == 1) {
        return boxes;
    }
    for (auto& line : fLines) {
        line.getRectsForPlaceholders(boxes);
    }
    return boxes;
}

PositionWithAffinity ParagraphImpl::getGlyphPositionAtCoordinate(SkScalar dx, SkScalar dy) {
    if (fText.isEmpty()) {
        return {0, Affinity::kDownstream};
    }

    this->ensureUTF16Mapping();

    std::vector<SkiaRsParaLayoutPoint> lineMetrics;
    lineMetrics.reserve(fLines.size());
    for (const auto& line : fLines) {
        lineMetrics.push_back({line.offset().fY, line.height()});
    }
    size_t idx = skia_rs_para_layout_select_line_for_y(lineMetrics.data(), lineMetrics.size(), dy);
    if (idx != EMPTY_INDEX) {
        return fLines[idx].getGlyphPositionAtCoordinate(dx);
    }
    return {0, Affinity::kDownstream};
}

SkRange<size_t> ParagraphImpl::getWordBoundary(unsigned offset) {
    if (fWords.empty()) {
        if (!fUnicode->getWords(fText.c_str(), fText.size(), nullptr, &fWords)) {
            return {0, 0};
        }
    }
    return from_ffi_range(
            skia_rs_para_layout_find_word_boundary(fWords.data(), fWords.size(), offset));
}

void ParagraphImpl::getLineMetrics(std::vector<LineMetrics>& metrics) {
    metrics.clear();
    for (auto& line : fLines) {
        metrics.emplace_back(line.getMetrics());
    }
}

SkSpan<const char> ParagraphImpl::text(TextRange textRange) {
    SkASSERT(textRange.start <= fText.size() && textRange.end <= fText.size());
    auto start = fText.c_str() + textRange.start;
    return SkSpan<const char>(start, textRange.width());
}

SkSpan<Cluster> ParagraphImpl::clusters(ClusterRange clusterRange) {
    SkASSERT(clusterRange.start < SkToSizeT(fClusters.size()) &&
             clusterRange.end <= SkToSizeT(fClusters.size()));
    return SkSpan<Cluster>(&fClusters[clusterRange.start], clusterRange.width());
}

Cluster& ParagraphImpl::cluster(ClusterIndex clusterIndex) {
    SkASSERT(clusterIndex < SkToSizeT(fClusters.size()));
    return fClusters[clusterIndex];
}

Run& ParagraphImpl::runByCluster(ClusterIndex clusterIndex) {
    auto start = cluster(clusterIndex);
    return this->run(start.fRunIndex);
}

SkSpan<Block> ParagraphImpl::blocks(BlockRange blockRange) {
    SkASSERT(blockRange.start < SkToSizeT(fTextStyles.size()) &&
             blockRange.end <= SkToSizeT(fTextStyles.size()));
    return SkSpan<Block>(&fTextStyles[blockRange.start], blockRange.width());
}

Block& ParagraphImpl::block(BlockIndex blockIndex) {
    SkASSERT(blockIndex < SkToSizeT(fTextStyles.size()));
    return fTextStyles[blockIndex];
}

void ParagraphImpl::setState(InternalState state) {
    auto inv = skia_rs_para_layout_plan_set_state(static_cast<uint32_t>(fState),
                                                  static_cast<uint32_t>(state));
    if (fState <= state) {
        fState = state;
        return;
    }
    fState = state;
    if (fState == kUnknown) {
        SkASSERT(false);
    }
    if (inv.clear_runs_and_clusters) {
        fRuns.clear();
        fClusters.clear();
    }
    if (inv.clear_lines) {
        fLines.clear();
    }
    if (inv.clear_picture) {
        fPicture = nullptr;
    }
}

void ParagraphImpl::computeEmptyMetrics() {
    bool emptyParagraph = fRuns.empty();
    TextStyle textStyle = paragraphStyle().getTextStyle();
    if (emptyParagraph && !fTextStyles.empty()) {
        textStyle = fTextStyles.back().fStyle;
    }

    auto typefaces = fontCollection()->findTypefaces(
            textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getFontArguments());
    auto typeface = typefaces.empty() ? nullptr : typefaces.front();

    SkFont font(typeface, textStyle.getFontSize());
    SkFontMetrics fm;
    font.getMetrics(&fm);

    auto res = skia_rs_para_layout_compute_empty_metrics(
            fm.fAscent,
            fm.fDescent,
            fm.fLeading,
            emptyParagraph,
            textStyle.getFontSize(),
            textStyle.getHeight(),
            textStyle.getHeightOverride(),
            textStyle.getHalfLeading(),
            static_cast<uint32_t>(paragraphStyle().getTextHeightBehavior()),
            fParagraphStyle.getStrutStyle().getStrutEnabled(),
            paragraphStyle().getStrutStyle().getForceStrutHeight(),
            SKIA_RS_LINE_METRICS_TO_FFI(fStrutMetrics));
    fEmptyMetrics = from_ffi_line_metrics(res);
}

SkString ParagraphImpl::getEllipsis() const {
    auto ellipsis8 = fParagraphStyle.getEllipsis();
    if (!ellipsis8.isEmpty()) {
        return ellipsis8;
    } else {
        return SkUnicode::convertUtf16ToUtf8(fParagraphStyle.getEllipsisUtf16());
    }
}

void ParagraphImpl::updateFontSize(size_t from, size_t to, SkScalar fontSize) {
    SkASSERT(from == 0 && to == fText.size());
    auto defaultStyle = fParagraphStyle.getTextStyle();
    defaultStyle.setFontSize(fontSize);
    fParagraphStyle.setTextStyle(defaultStyle);

    for (auto& textStyle : fTextStyles) {
        textStyle.fStyle.setFontSize(fontSize);
    }

    fState = std::min(fState, kIndexed);
    fOldWidth = 0;
    fOldHeight = 0;
}

void ParagraphImpl::updateTextAlign(TextAlign textAlign) {
    fParagraphStyle.setTextAlign(textAlign);
    if (fState >= kLineBroken) {
        fState = kLineBroken;
    }
}

void ParagraphImpl::updateForegroundPaint(size_t from, size_t to, SkPaint paint) {
    SkASSERT(from == 0 && to == fText.size());
    auto defaultStyle = fParagraphStyle.getTextStyle();
    defaultStyle.setForegroundColor(paint);
    fParagraphStyle.setTextStyle(defaultStyle);

    for (auto& textStyle : fTextStyles) {
        textStyle.fStyle.setForegroundColor(paint);
    }
}

void ParagraphImpl::updateBackgroundPaint(size_t from, size_t to, SkPaint paint) {
    SkASSERT(from == 0 && to == fText.size());
    auto defaultStyle = fParagraphStyle.getTextStyle();
    defaultStyle.setBackgroundColor(paint);
    fParagraphStyle.setTextStyle(defaultStyle);

    for (auto& textStyle : fTextStyles) {
        textStyle.fStyle.setBackgroundColor(paint);
    }
}

TArray<TextIndex> ParagraphImpl::countSurroundingGraphemes(TextRange textRange) const {
    auto buf = skia_rs_para_layout_count_surrounding_graphemes(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            fText.size(),
            to_ffi_range(textRange));
    TArray<TextIndex> graphemes;
    graphemes.reserve_exact(SkToInt(buf.len));
    for (size_t i = 0; i < buf.len; ++i) {
        graphemes.emplace_back(buf.ptr[i]);
    }
    skia_rs_para_layout_free_usize_buf(buf);
    return graphemes;
}

TextIndex ParagraphImpl::findPreviousGraphemeBoundary(TextIndex utf8) const {
    return skia_rs_para_layout_find_prev_grapheme(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            utf8);
}

TextIndex ParagraphImpl::findNextGraphemeBoundary(TextIndex utf8) const {
    return skia_rs_para_layout_find_next_grapheme(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            fText.size(),
            utf8);
}

TextIndex ParagraphImpl::findNextGlyphClusterBoundary(TextIndex utf8) const {
    return skia_rs_para_layout_find_next_glyph_cluster(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            fText.size(),
            utf8);
}

TextIndex ParagraphImpl::findPreviousGlyphClusterBoundary(TextIndex utf8) const {
    return skia_rs_para_layout_find_prev_glyph_cluster(
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            utf8);
}

void ParagraphImpl::ensureUTF16Mapping() {
    fillUTF16MappingOnce([&] {
        SkUnicode::extractUtfConversionMapping(
                this->text(),
                [&](size_t index) { fUTF8IndexForUTF16Index.emplace_back(index); },
                [&](size_t index) { fUTF16IndexForUTF8Index.emplace_back(index); });
    });
}

void ParagraphImpl::visit(const Visitor& visitor) {
    int lineNumber = 0;
    for (auto& line : fLines) {
        line.ensureTextBlobCachePopulated();
        for (auto& rec : line.fTextBlobCache) {
            if (rec.fBlob == nullptr) {
                continue;
            }
            SkTextBlob::Iter iter(*rec.fBlob);
            SkTextBlob::Iter::ExperimentalRun run;

            STArray<128, uint32_t> clusterStorage;
            const Run* R = rec.fVisitor_Run;
            const uint32_t* clusterPtr = R->clusterIndexes().data();

            if (R->fClusterStart > 0) {
                int count = R->clusterIndexes().size();
                clusterStorage.reset(count);
                for (int i = 0; i < count; ++i) {
                    clusterStorage[i] = R->globalClusterIndex(i);
                }
                clusterPtr = &clusterStorage[0];
            }
            clusterPtr += rec.fVisitor_Pos;

            while (iter.experimentalNext(&run)) {
                const Paragraph::VisitorInfo info = {
                    run.font,
                    rec.fOffset,
                    rec.fClipRect.fRight,
                    run.count,
                    run.glyphs,
                    run.positions,
                    clusterPtr,
                    0,
                };
                visitor(lineNumber, &info);
                clusterPtr += run.count;
            }
        }
        visitor(lineNumber, nullptr);
        lineNumber += 1;
    }
}

int ParagraphImpl::getLineNumberAt(TextIndex codeUnitIndex) const {
    std::vector<SkiaRsParaLayoutRange> ranges;
    ranges.reserve(fLines.size());
    for (const auto& line : fLines) {
        ranges.push_back(to_ffi_range(line.textWithNewlines()));
    }
    return skia_rs_para_layout_find_line_number_at(
            ranges.data(), ranges.size(), fText.size(), codeUnitIndex);
}

int ParagraphImpl::getLineNumberAtUTF16Offset(size_t codeUnitIndex) {
    this->ensureUTF16Mapping();
    if (codeUnitIndex >= SkToSizeT(fUTF8IndexForUTF16Index.size())) {
        return -1;
    }
    const TextIndex utf8 = fUTF8IndexForUTF16Index[codeUnitIndex];
    return getLineNumberAt(utf8);
}

bool ParagraphImpl::getLineMetricsAt(int lineNumber, LineMetrics* lineMetrics) const {
    if (lineNumber < 0 || lineNumber >= fLines.size()) {
        return false;
    }
    auto& line = fLines[lineNumber];
    if (lineMetrics) {
        *lineMetrics = line.getMetrics();
    }
    return true;
}

TextRange ParagraphImpl::getActualTextRange(int lineNumber, bool includeSpaces) const {
    if (lineNumber < 0 || lineNumber >= fLines.size()) {
        return EMPTY_TEXT;
    }
    auto& line = fLines[lineNumber];
    return includeSpaces ? line.text() : line.trimmedText();
}

bool ParagraphImpl::getGlyphClusterAt(TextIndex codeUnitIndex, GlyphClusterInfo* glyphInfo) {
    const int lineNumber = getLineNumberAt(codeUnitIndex);
    if (lineNumber == -1) {
        return false;
    }
    auto& line = fLines[lineNumber];
    for (auto c = line.clustersWithSpaces().start; c < line.clustersWithSpaces().end; ++c) {
        auto& cluster = fClusters[c];
        if (cluster.contains(codeUnitIndex)) {
            std::vector<TextBox> boxes;
            line.getRectsForRange(
                    cluster.textRange(), RectHeightStyle::kTight, RectWidthStyle::kTight, boxes);
            if (!boxes.empty()) {
                if (glyphInfo) {
                    *glyphInfo = {boxes[0].rect, cluster.textRange(), boxes[0].direction};
                }
                return true;
            }
        }
    }
    return false;
}

bool ParagraphImpl::getClosestGlyphClusterAt(SkScalar dx,
                                             SkScalar dy,
                                             GlyphClusterInfo* glyphInfo) {
    const PositionWithAffinity res = this->getGlyphPositionAtCoordinate(dx, dy);
    SkASSERT(res.position != 0 || res.affinity != Affinity::kUpstream);
    const size_t utf16Offset = res.position + (res.affinity == Affinity::kDownstream ? 0 : -1);
    this->ensureUTF16Mapping();
    SkASSERT(utf16Offset < SkToSizeT(fUTF8IndexForUTF16Index.size()));
    return this->getGlyphClusterAt(fUTF8IndexForUTF16Index[utf16Offset], glyphInfo);
}

bool ParagraphImpl::getGlyphInfoAtUTF16Offset(size_t codeUnitIndex, GlyphInfo* glyphInfo) {
    this->ensureUTF16Mapping();
    if (codeUnitIndex >= SkToSizeT(fUTF8IndexForUTF16Index.size())) {
        return false;
    }
    const TextIndex utf8 = fUTF8IndexForUTF16Index[codeUnitIndex];
    const int lineNumber = getLineNumberAt(utf8);
    if (lineNumber == -1) {
        return false;
    }
    if (glyphInfo == nullptr) {
        return true;
    }
    const TextLine& line = fLines[lineNumber];
    const TextIndex startIndex = findPreviousGraphemeBoundary(utf8);
    const TextIndex endIndex = findNextGraphemeBoundary(utf8 + 1);
    const ClusterIndex glyphClusterIndex = clusterIndex(utf8);
    const Cluster& glyphCluster = cluster(glyphClusterIndex);

    std::vector<TextBox> boxes;
    line.getRectsForRange(
            {startIndex, endIndex}, RectHeightStyle::kTight, RectWidthStyle::kTight, boxes);
    if (glyphInfo && !boxes.empty()) {
        *glyphInfo = {
            boxes[0].rect,
            {fUTF16IndexForUTF8Index[startIndex], fUTF16IndexForUTF8Index[endIndex]},
            boxes[0].direction,
            glyphCluster.run(this).isEllipsis(),
        };
    }
    return true;
}

bool ParagraphImpl::getClosestUTF16GlyphInfoAt(SkScalar dx, SkScalar dy, GlyphInfo* glyphInfo) {
    const PositionWithAffinity res = this->getGlyphPositionAtCoordinate(dx, dy);
    SkASSERT(res.position != 0 || res.affinity != Affinity::kUpstream);
    const size_t utf16Offset = res.position + (res.affinity == Affinity::kDownstream ? 0 : -1);
    return getGlyphInfoAtUTF16Offset(utf16Offset, glyphInfo);
}

SkFont ParagraphImpl::getFontAt(TextIndex codeUnitIndex) const {
    std::vector<SkiaRsParaLayoutRange> ranges;
    ranges.reserve(fRuns.size());
    for (const auto& run : fRuns) {
        ranges.push_back(to_ffi_range(run.textRange()));
    }
    size_t idx = skia_rs_para_layout_find_font_run_at(ranges.data(), ranges.size(), codeUnitIndex);
    if (idx != EMPTY_INDEX) {
        return fRuns[idx].font();
    }
    return SkFont();
}

SkFont ParagraphImpl::getFontAtUTF16Offset(size_t codeUnitIndex) {
    ensureUTF16Mapping();
    if (codeUnitIndex >= SkToSizeT(fUTF8IndexForUTF16Index.size())) {
        return SkFont();
    }
    return getFontAt(fUTF8IndexForUTF16Index[codeUnitIndex]);
}

std::vector<Paragraph::FontInfo> ParagraphImpl::getFonts() const {
    std::vector<FontInfo> results;
    for (auto& run : fRuns) {
        results.emplace_back(run.font(), run.textRange());
    }
    return results;
}

void ParagraphImpl::extendedVisit(const ExtendedVisitor& visitor) {
    int lineNumber = 0;
    for (auto& line : fLines) {
        line.iterateThroughVisualRuns(
                false,
                [&](const Run* run,
                    SkScalar runOffsetInLine,
                    TextRange textRange,
                    SkScalar* runWidthInLine) {
                    *runWidthInLine = line.iterateThroughSingleRunByStyles(
                            TextLine::TextAdjustment::GlyphCluster,
                            run,
                            runOffsetInLine,
                            textRange,
                            StyleType::kNone,
                            [&](TextRange tr,
                                const TextStyle& style,
                                const TextLine::ClipContext& context) {
                                if (context.size == 0) {
                                    return;
                                }
                                SkScalar correctedBaseline =
                                        skia_rs_para_layout_line_corrected_baseline(
                                                line.baseline(), style.getBaselineShift());
                                SkPoint offset =
                                        SkPoint::Make(line.offset().fX + context.fTextShift,
                                                      line.offset().fY + correctedBaseline);
                                SkRect rect = context.clip.makeOffset(line.offset());
                                AutoSTArray<16, SkRect> glyphBounds;
                                glyphBounds.reset(SkToInt(run->size()));
                                run->font().getBounds(run->glyphs(), glyphBounds, nullptr);
                                STArray<128, uint32_t> clusterStorage;
                                const uint32_t* clusterPtr = run->clusterIndexes().data();
                                if (run->fClusterStart > 0) {
                                    clusterStorage.reset(context.size);
                                    for (size_t i = 0; i < context.size; ++i) {
                                        clusterStorage[i] = run->globalClusterIndex(i);
                                    }
                                    clusterPtr = &clusterStorage[0];
                                }
                                const Paragraph::ExtendedVisitorInfo info = {
                                    run->font(),
                                    offset,
                                    SkSize::Make(rect.width(), rect.height()),
                                    SkToS16(context.size),
                                    &run->glyphs()[context.pos],
                                    &run->fGlyphData->positions()[context.pos],
                                    &glyphBounds[context.pos],
                                    clusterPtr,
                                    0,
                                };
                                visitor(lineNumber, &info);
                            });
                    return true;
                });
        visitor(lineNumber, nullptr);
        lineNumber += 1;
    }
}

int ParagraphImpl::getPath(int lineNumber, SkPath* dest) {
    SkPathBuilder builder;
    int notConverted = 0;
    auto& line = fLines[lineNumber];
    line.iterateThroughVisualRuns(
            false,
            [&](const Run* run,
                SkScalar runOffsetInLine,
                TextRange textRange,
                SkScalar* runWidthInLine) {
                *runWidthInLine = line.iterateThroughSingleRunByStyles(
                        TextLine::TextAdjustment::GlyphCluster,
                        run,
                        runOffsetInLine,
                        textRange,
                        StyleType::kNone,
                        [&](TextRange tr,
                            const TextStyle& style,
                            const TextLine::ClipContext& context) {
                            if (context.size == 0) {
                                return;
                            }
                            const SkFont& font = run->font();
                            SkScalar correctedBaseline =
                                    skia_rs_para_layout_line_corrected_baseline(
                                            line.baseline(), style.getBaselineShift());
                            SkPoint offset = SkPoint::Make(line.offset().fX + context.fTextShift,
                                                           line.offset().fY + correctedBaseline);
                            SkRect rect = context.clip.makeOffset(offset);
                            struct Rec {
                                SkPathBuilder* fBuilder;
                                SkPoint fOffset;
                                const SkPoint* fPos;
                                int fNotConverted;
                            } rec = {&builder,
                                     SkPoint::Make(rect.left(), rect.top()),
                                     &run->positions()[context.pos],
                                     0};
                            font.getPaths(
                                    {&run->glyphs()[context.pos], context.size},
                                    [](const SkPath* path, const SkMatrix& mx, void* ctx) {
                                        Rec* rec = reinterpret_cast<Rec*>(ctx);
                                        if (path) {
                                            SkMatrix total = mx;
                                            total.postTranslate(rec->fPos->fX + rec->fOffset.fX,
                                                                rec->fPos->fY + rec->fOffset.fY);
                                            rec->fBuilder->addPath(*path, total);
                                        } else {
                                            rec->fNotConverted++;
                                        }
                                        rec->fPos += 1;
                                    },
                                    &rec);
                            notConverted += rec.fNotConverted;
                        });
                *dest = builder.detach();
                return true;
            });

    return notConverted;
}

SkPath Paragraph::GetPath(SkTextBlob* textBlob) {
    SkPathBuilder builder;
    SkTextBlobRunIterator iter(textBlob);
    while (!iter.done()) {
        SkFont font = iter.font();
        struct Rec {
            SkPathBuilder* fBuilder;
            SkPoint fOffset;
            const SkPoint* fPos;
        } rec = {&builder, {textBlob->bounds().left(), textBlob->bounds().top()}, iter.points()};
        font.getPaths(
                {iter.glyphs(), iter.glyphCount()},
                [](const SkPath* src, const SkMatrix& mx, void* ctx) {
                    Rec* rec = (Rec*)ctx;
                    if (src) {
                        SkMatrix tmp(mx);
                        tmp.postTranslate(rec->fPos->fX - rec->fOffset.fX,
                                          rec->fPos->fY - rec->fOffset.fY);
                        rec->fBuilder->addPath(*src, tmp);
                    }
                    rec->fPos += 1;
                },
                &rec);
        iter.next();
    }
    return builder.detach();
}

bool ParagraphImpl::containsEmoji(SkTextBlob* textBlob) {
    bool result = false;
    SkTextBlobRunIterator iter(textBlob);
    while (!iter.done() && !result) {
        this->getUnicode()->forEachCodepoint(
                iter.text(),
                iter.textSize(),
                [&](SkUnichar unichar, int32_t start, int32_t end, int32_t count) {
                    if (this->getUnicode()->isEmoji(unichar)) {
                        result = true;
                    }
                });
        iter.next();
    }
    return result;
}

bool ParagraphImpl::containsColorFontOrBitmap(SkTextBlob* textBlob) {
    SkTextBlobRunIterator iter(textBlob);
    bool flag = false;
    while (!iter.done() && !flag) {
        iter.font().getPaths(
                {(const SkGlyphID*)iter.glyphs(), iter.glyphCount()},
                [](const SkPath* path, const SkMatrix& mx, void* ctx) {
                    if (path == nullptr) {
                        bool* flag1 = (bool*)ctx;
                        *flag1 = true;
                    }
                },
                &flag);
        iter.next();
    }
    return flag;
}

}  // namespace textlayout
}  // namespace skia
