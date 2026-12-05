/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.12 (`//modules/skplaintexteditor:editor_lib`) replacing both
// `modules/skplaintexteditor/src/stringslice.cpp` and `modules/skplaintexteditor/src/editor.cpp`.
// Delegates all `StringSlice` buffer math/mutations and `Editor` UTF-8/line-splitting/cursor/
// selection/hit-testing/copy/remove/layout logic to safe Rust (`skia-rs-editor` via
// `skia-rs-ffi/src/editor.rs`).

#include "modules/skplaintexteditor/include/editor.h"
#include "modules/skplaintexteditor/include/stringslice.h"
#include "modules/skplaintexteditor/src/shape.h"

#include "include/core/SkCanvas.h"
#include "include/core/SkPaint.h"
#include "include/core/SkRect.h"

#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <new>
#include <utility>
#include <vector>

using namespace SkPlainTextEditor;

extern "C" {

struct SkiaRsEditorIPoint {
    int32_t x;
    int32_t y;
};

struct SkiaRsEditorRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsEditorIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct SkiaRsEditorTextPosition {
    size_t text_byte_index;
    size_t paragraph_index;
};

struct SkiaRsEditorLineView {
    const uint8_t* text_ptr;
    size_t text_len;
    const SkiaRsEditorRect* cursor_pos_ptr;
    size_t cursor_pos_len;
    const size_t* line_end_offsets_ptr;
    size_t line_end_offsets_len;
    const uint8_t* word_boundaries_ptr;
    size_t word_boundaries_len;
    SkiaRsEditorIPoint origin;
    bool has_blob_bounds;
    SkiaRsEditorIRect blob_bounds_round_out;
    int32_t height;
};

struct SkiaRsEditorRemovePlan {
    int32_t kind;
    size_t start_paragraph;
    size_t start_byte;
    size_t end_paragraph;
    size_t end_byte_or_len;
    SkiaRsEditorTextPosition result_pos;
};

struct SkiaRsEditorLineRange {
    size_t start;
    size_t len;
};

struct SkiaRsEditorLineRanges {
    SkiaRsEditorLineRange* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsEditorRects {
    SkiaRsEditorRect* ptr;
    size_t len;
    size_t cap;
};

// StringSlice FFI
size_t skia_rs_editor_stringslice_round_capacity(size_t size);
void skia_rs_editor_stringslice_compute_insert(size_t cur_len,
                                               size_t offset,
                                               size_t insert_len,
                                               size_t* out_clamped_offset,
                                               size_t* out_new_len);
void skia_rs_editor_stringslice_insert_in_place(uint8_t* buf_ptr,
                                                size_t buf_cap,
                                                size_t* cur_len_ptr,
                                                size_t offset,
                                                const uint8_t* text_ptr,
                                                size_t length);
void skia_rs_editor_stringslice_remove_in_place(uint8_t* buf_ptr,
                                                size_t buf_cap,
                                                size_t* cur_len_ptr,
                                                size_t offset,
                                                size_t length);

// Editor FFI
bool skia_rs_editor_valid_utf8(const uint8_t* utf8_ptr, size_t utf8_len);
size_t skia_rs_editor_count_newlines(const uint8_t* utf8_ptr, size_t utf8_len);
SkiaRsEditorLineRanges skia_rs_editor_split_lines(const uint8_t* utf8_ptr, size_t utf8_len);
void skia_rs_editor_free_line_ranges(SkiaRsEditorLineRanges buf);

SkiaRsEditorTextPosition skia_rs_editor_move(const SkiaRsEditorLineView* lines_ptr,
                                             size_t lines_len,
                                             int32_t movement,
                                             SkiaRsEditorTextPosition pos);
SkiaRsEditorTextPosition skia_rs_editor_get_position(const SkiaRsEditorLineView* lines_ptr,
                                                     size_t lines_len,
                                                     int32_t width,
                                                     SkiaRsEditorIPoint xy);
SkiaRsEditorRect skia_rs_editor_get_location(const SkiaRsEditorLineView* lines_ptr,
                                             size_t lines_len,
                                             SkiaRsEditorTextPosition cursor);
size_t skia_rs_editor_copy(const SkiaRsEditorLineView* lines_ptr,
                           size_t lines_len,
                           SkiaRsEditorTextPosition pos1,
                           SkiaRsEditorTextPosition pos2,
                           uint8_t* dst_ptr);
SkiaRsEditorRemovePlan skia_rs_editor_plan_remove(const SkiaRsEditorLineView* lines_ptr,
                                                  size_t lines_len,
                                                  SkiaRsEditorTextPosition pos1,
                                                  SkiaRsEditorTextPosition pos2);
SkiaRsEditorRects skia_rs_editor_selection_rects(const SkiaRsEditorLineView* lines_ptr,
                                                 size_t lines_len,
                                                 SkiaRsEditorTextPosition sel_begin,
                                                 SkiaRsEditorTextPosition sel_end);
void skia_rs_editor_free_rects(SkiaRsEditorRects buf);
int32_t skia_rs_editor_compute_line_origins(const int32_t* heights_ptr,
                                            size_t heights_len,
                                            SkiaRsEditorIPoint* out_origins_ptr);

}  // extern "C"

static_assert(sizeof(SkRect) == sizeof(SkiaRsEditorRect) &&
                      offsetof(SkRect, fLeft) == offsetof(SkiaRsEditorRect, left) &&
                      offsetof(SkRect, fTop) == offsetof(SkiaRsEditorRect, top) &&
                      offsetof(SkRect, fRight) == offsetof(SkiaRsEditorRect, right) &&
                      offsetof(SkRect, fBottom) == offsetof(SkiaRsEditorRect, bottom),
              "SkRect and SkiaRsEditorRect layouts must match");
static_assert(sizeof(SkIPoint) == sizeof(SkiaRsEditorIPoint) &&
                      offsetof(SkIPoint, fX) == offsetof(SkiaRsEditorIPoint, x) &&
                      offsetof(SkIPoint, fY) == offsetof(SkiaRsEditorIPoint, y),
              "SkIPoint and SkiaRsEditorIPoint layouts must match");

// ============================================================================
// StringSlice (`stringslice.cpp`)
// ============================================================================

void StringSlice::FreeWrapper::operator()(void* t) { std::free(t); }

StringSlice::StringSlice(StringSlice&& that)
        : fPtr(std::move(that.fPtr))
        , fLength(that.fLength)
        , fCapacity(that.fCapacity) {
    that.fLength = 0;
    that.fCapacity = 0;
}

StringSlice& StringSlice::operator=(StringSlice&& that) {
    if (this != &that) {
        this->~StringSlice();
        new (this) StringSlice(std::move(that));
    }
    return *this;
}

StringSlice& StringSlice::operator=(const StringSlice& that) {
    if (this != &that) {
        fLength = 0;
        if (that.size() > 0) {
            this->insert(0, that.begin(), that.size());
        }
    }
    return *this;
}

void StringSlice::insert(std::size_t offset, const char* text, std::size_t length) {
    if (length) {
        size_t clampedOffset = 0;
        size_t newLen = 0;
        skia_rs_editor_stringslice_compute_insert(fLength, offset, length, &clampedOffset, &newLen);
        this->reserve(newLen);
        assert(fPtr.get());
        skia_rs_editor_stringslice_insert_in_place(
                reinterpret_cast<uint8_t*>(fPtr.get()),
                fCapacity,
                &fLength,
                clampedOffset,
                reinterpret_cast<const uint8_t*>(text),
                length);
    }
}

void StringSlice::remove(std::size_t offset, std::size_t length) {
    if (length && offset < fLength) {
        skia_rs_editor_stringslice_remove_in_place(
                reinterpret_cast<uint8_t*>(fPtr.get()), fCapacity, &fLength, offset, length);
    }
}

void StringSlice::realloc(std::size_t size) {
    fCapacity = skia_rs_editor_stringslice_round_capacity(size);
    assert(fCapacity >= size);
    fPtr.reset((char*)std::realloc(fPtr.release(), fCapacity));
    assert(fCapacity >= fLength);
}

// ============================================================================
// Editor helpers
// ============================================================================

namespace {

inline SkiaRsEditorTextPosition to_ffi_pos(Editor::TextPosition p) {
    return {p.fTextByteIndex, p.fParagraphIndex};
}

inline Editor::TextPosition from_ffi_pos(SkiaRsEditorTextPosition p) {
    return {p.text_byte_index, p.paragraph_index};
}

inline int32_t to_ffi_movement(Editor::Movement m) {
    switch (m) {
        case Editor::Movement::kNowhere:   return 0;
        case Editor::Movement::kLeft:      return 1;
        case Editor::Movement::kUp:        return 2;
        case Editor::Movement::kRight:     return 3;
        case Editor::Movement::kDown:      return 4;
        case Editor::Movement::kHome:      return 5;
        case Editor::Movement::kEnd:       return 6;
        case Editor::Movement::kWordLeft:  return 7;
        case Editor::Movement::kWordRight: return 8;
    }
    return 0;
}

template <typename TextLineT>
struct LineViews {
    std::vector<std::vector<uint8_t>> wordMasks;
    std::vector<SkiaRsEditorLineView> views;

    LineViews(const std::vector<TextLineT>& lines, bool needWords, bool needBlobBounds) {
        views.reserve(lines.size());
        if (needWords) {
            wordMasks.resize(lines.size());
        }
        for (size_t i = 0; i < lines.size(); ++i) {
            const auto& l = lines[i];
            const uint8_t* wbPtr = nullptr;
            size_t wbLen = 0;
            if (needWords && !l.fWordBoundaries.empty()) {
                auto& mask = wordMasks[i];
                mask.resize(l.fWordBoundaries.size(), 0);
                for (size_t k = 0; k < l.fWordBoundaries.size(); ++k) {
                    mask[k] = l.fWordBoundaries[k] ? 1 : 0;
                }
                wbPtr = mask.data();
                wbLen = mask.size();
            }

            bool hasBlob = false;
            SkiaRsEditorIRect blobBounds{0, 0, 0, 0};
            if (needBlobBounds && l.fBlob) {
                SkIRect r = l.fBlob->bounds().roundOut();
                hasBlob = true;
                blobBounds = {r.fLeft, r.fTop, r.fRight, r.fBottom};
            }

            views.push_back(SkiaRsEditorLineView{
                    reinterpret_cast<const uint8_t*>(l.fText.begin()),
                    l.fText.size(),
                    reinterpret_cast<const SkiaRsEditorRect*>(l.fCursorPos.data()),
                    l.fCursorPos.size(),
                    l.fLineEndOffsets.data(),
                    l.fLineEndOffsets.size(),
                    wbPtr,
                    wbLen,
                    {l.fOrigin.x(), l.fOrigin.y()},
                    hasBlob,
                    blobBounds,
                    l.fHeight});
        }
    }
};

}  // namespace

// ============================================================================
// Editor (`editor.cpp`)
// ============================================================================

void Editor::markDirty(TextLine* line) {
    line->fBlob = nullptr;
    line->fShaped = false;
    line->fWordBoundaries = std::vector<bool>();
}

void Editor::setFont(SkFont font) {
    if (font != fFont) {
        fFont = std::move(font);
        fNeedsReshape = true;
        for (auto& l : fLines) {
            this->markDirty(&l);
        }
    }
}

void Editor::setFontMgr(sk_sp<SkFontMgr> fontMgr) {
    fFontMgr = std::move(fontMgr);
    fNeedsReshape = true;
    for (auto& l : fLines) {
        this->markDirty(&l);
    }
}

void Editor::setWidth(int w) {
    if (fWidth != w) {
        fWidth = w;
        fNeedsReshape = true;
        for (auto& l : fLines) {
            this->markDirty(&l);
        }
    }
}

Editor::TextPosition Editor::getPosition(SkIPoint xy) {
    this->reshapeAll();
    LineViews lv(fLines, /*needWords=*/false, /*needBlobBounds=*/true);
    return from_ffi_pos(skia_rs_editor_get_position(
            lv.views.data(), lv.views.size(), fWidth, {xy.x(), xy.y()}));
}

SkRect Editor::getLocation(Editor::TextPosition cursor) {
    this->reshapeAll();
    LineViews lv(fLines, /*needWords=*/false, /*needBlobBounds=*/false);
    SkiaRsEditorRect r =
            skia_rs_editor_get_location(lv.views.data(), lv.views.size(), to_ffi_pos(cursor));
    return SkRect{r.left, r.top, r.right, r.bottom};
}

Editor::TextPosition Editor::insert(TextPosition pos, const char* utf8Text, size_t byteLen) {
    if (0 == byteLen ||
        !skia_rs_editor_valid_utf8(reinterpret_cast<const uint8_t*>(utf8Text), byteLen)) {
        return pos;
    }
    pos = this->move(Editor::Movement::kNowhere, pos);
    fNeedsReshape = true;
    if (pos.fParagraphIndex < fLines.size()) {
        fLines[pos.fParagraphIndex].fText.insert(pos.fTextByteIndex, utf8Text, byteLen);
        this->markDirty(&fLines[pos.fParagraphIndex]);
    } else {
        SkASSERT(pos.fParagraphIndex == fLines.size());
        SkASSERT(pos.fTextByteIndex == 0);
        fLines.push_back(Editor::TextLine(StringSlice(utf8Text, byteLen)));
    }
    pos = Editor::TextPosition{pos.fTextByteIndex + byteLen, pos.fParagraphIndex};
    size_t newlinecount = skia_rs_editor_count_newlines(
            reinterpret_cast<const uint8_t*>(fLines[pos.fParagraphIndex].fText.begin()),
            fLines[pos.fParagraphIndex].fText.size());
    if (newlinecount > 0) {
        StringSlice src = std::move(fLines[pos.fParagraphIndex].fText);
        SkiaRsEditorLineRanges ranges = skia_rs_editor_split_lines(
                reinterpret_cast<const uint8_t*>(src.begin()), src.size());
        auto next = fLines.begin() + pos.fParagraphIndex + 1;
        fLines.insert(next, newlinecount, TextLine());
        for (size_t i = 0; i < ranges.len && pos.fParagraphIndex + i < fLines.size(); ++i) {
            const auto& r = ranges.ptr[i];
            fLines[pos.fParagraphIndex + i].fText = StringSlice(src.begin() + r.start, r.len);
        }
        skia_rs_editor_free_line_ranges(ranges);
    }
    return pos;
}

Editor::TextPosition Editor::remove(TextPosition pos1, TextPosition pos2) {
    LineViews lv(fLines, /*needWords=*/false, /*needBlobBounds=*/false);
    SkiaRsEditorRemovePlan plan = skia_rs_editor_plan_remove(
            lv.views.data(), lv.views.size(), to_ffi_pos(pos1), to_ffi_pos(pos2));
    if (plan.kind == 0) {
        return from_ffi_pos(plan.result_pos);
    }
    fNeedsReshape = true;
    if (plan.kind == 1) {
        fLines[plan.start_paragraph].fText.remove(plan.start_byte, plan.end_byte_or_len);
        this->markDirty(&fLines[plan.start_paragraph]);
    } else if (plan.kind == 2) {
        auto& line = fLines[plan.start_paragraph];
        line.fText.remove(plan.start_byte, line.fText.size() - plan.start_byte);
        const auto& endText = fLines[plan.end_paragraph].fText;
        line.fText.insert(plan.start_byte,
                          endText.begin() + plan.end_byte_or_len,
                          endText.size() - plan.end_byte_or_len);
        this->markDirty(&line);
        fLines.erase(fLines.begin() + plan.start_paragraph + 1,
                     fLines.begin() + plan.end_paragraph + 1);
    }
    return from_ffi_pos(plan.result_pos);
}

size_t Editor::copy(TextPosition pos1, TextPosition pos2, char* dst) const {
    LineViews lv(fLines, /*needWords=*/false, /*needBlobBounds=*/false);
    return skia_rs_editor_copy(lv.views.data(),
                               lv.views.size(),
                               to_ffi_pos(pos1),
                               to_ffi_pos(pos2),
                               reinterpret_cast<uint8_t*>(dst));
}

Editor::TextPosition Editor::move(Editor::Movement move, Editor::TextPosition pos) const {
    const bool needWords = (move == Editor::Movement::kWordLeft ||
                            move == Editor::Movement::kWordRight);
    LineViews lv(fLines, needWords, /*needBlobBounds=*/false);
    return from_ffi_pos(skia_rs_editor_move(
            lv.views.data(), lv.views.size(), to_ffi_movement(move), to_ffi_pos(pos)));
}

void Editor::paint(SkCanvas* c, PaintOpts options) {
    this->reshapeAll();
    if (!c) {
        return;
    }

    c->drawPaint(SkPaint(options.fBackgroundColor));

    SkPaint selection = SkPaint(options.fSelectionColor);
    {
        LineViews lv(fLines, /*needWords=*/false, /*needBlobBounds=*/false);
        SkiaRsEditorRects rects = skia_rs_editor_selection_rects(
                lv.views.data(),
                lv.views.size(),
                to_ffi_pos(options.fSelectionBegin),
                to_ffi_pos(options.fSelectionEnd));
        for (size_t i = 0; i < rects.len; ++i) {
            const auto& r = rects.ptr[i];
            c->drawRect(SkRect{r.left, r.top, r.right, r.bottom}, selection);
        }
        skia_rs_editor_free_rects(rects);
    }

    if (fLines.size() > 0) {
        c->drawRect(Editor::getLocation(options.fCursor), SkPaint(options.fCursorColor));
    }

    SkPaint foreground = SkPaint(options.fForegroundColor);
    for (const TextLine& line : fLines) {
        if (line.fBlob) {
            c->drawTextBlob(line.fBlob.get(), line.fOrigin.x(), line.fOrigin.y(), foreground);
        }
    }
}

void Editor::reshapeAll() {
    if (fNeedsReshape) {
        if (fLines.empty()) {
            fLines.push_back(TextLine());
        }
        float shape_width = static_cast<float>(fWidth);
        for (TextLine& line : fLines) {
            if (!line.fShaped) {
                ShapeResult result = Shape(line.fText.begin(),
                                           line.fText.size(),
                                           fFont,
                                           fFontMgr,
                                           fLocale,
                                           shape_width);
                line.fBlob           = std::move(result.blob);
                line.fLineEndOffsets = std::move(result.lineBreakOffsets);
                line.fCursorPos      = std::move(result.glyphBounds);
                line.fWordBoundaries = std::move(result.wordBreaks);
                line.fHeight         = result.verticalAdvance;
                line.fShaped = true;
            }
        }
        std::vector<int32_t> heights(fLines.size());
        for (size_t i = 0; i < fLines.size(); ++i) {
            heights[i] = fLines[i].fHeight;
        }
        std::vector<SkiaRsEditorIPoint> origins(fLines.size());
        fHeight = skia_rs_editor_compute_line_origins(
                heights.data(), heights.size(), origins.data());
        for (size_t i = 0; i < fLines.size(); ++i) {
            fLines[i].fOrigin = {origins[i].x, origins[i].y};
        }
        fNeedsReshape = false;
    }
}
