/*
 * Copyright 2018 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#ifndef SkPDFTag_DEFINED
#define SkPDFTag_DEFINED

#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/docs/SkPDFDocument.h"
#include "src/pdf/SkPDFTypes.h"

#include <cstddef>

class SkPDFDocument;
struct SkPoint;
struct SkiaRsPdfStructTree;

class SkPDFStructTree {
public:
    SkPDFStructTree(SkPDF::StructureElementNode*, SkPDF::Metadata::Outline);
    SkPDFStructTree(const SkPDFStructTree&) = delete;
    SkPDFStructTree& operator=(const SkPDFStructTree&) = delete;
    SkPDFStructTree(SkPDFStructTree&&) = delete;
    SkPDFStructTree& operator=(SkPDFStructTree&&) = delete;
    ~SkPDFStructTree();

    class Mark {
        SkiaRsPdfStructTree* fTree = nullptr;
        size_t fElemIdx = 0;
        size_t fMarkIndex = 0;
    public:
        Mark(SkiaRsPdfStructTree* tree, size_t elemIdx, size_t markIndex)
            : fTree(tree), fElemIdx(elemIdx), fMarkIndex(markIndex) {}
        Mark() = default;
        Mark(const Mark&) = default;
        Mark& operator=(const Mark&) = default;
        Mark(Mark&&) = default;
        Mark& operator=(Mark&&) = default;

        explicit operator bool() const { return fTree != nullptr; }
        int mcid() const;
        int elemId() const;
        SkString structType() const;
        void accumulate(SkPoint);
    };

    SkPDFStructTree::Mark createMarkForElemId(int elemId, unsigned pageIndex,
                                              SkPDFParentTreeKey& structParentsKey);

    static constexpr SkPDFIndirectReference kPageContentStreamRef = SkPDFIndirectReference{-2};
    void setContentStreamRefForStructParentsKey(SkPDFParentTreeKey structParentsKey,
                                                SkPDFIndirectReference contentStreamRef);

    SkPDFParentTreeKey createStructParentKeyForElemId(int elemId, unsigned pageIndex,
                                                      SkPDFIndirectReference contentItemRef);

    void addStructElemTitle(int elemId, SkSpan<const char>);

    SkiaRsPdfStructTree* rustTree() const { return fRustTree; }

private:
    void move(SkPDF::StructureElementNode& node, bool hasParent, size_t parentIdx, bool wantTitle);

    SkiaRsPdfStructTree* fRustTree = nullptr;
};

#endif
