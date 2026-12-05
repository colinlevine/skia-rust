/*
 * Copyright 2010 The Android Open Source Project
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#ifndef SkPDFFormXObject_DEFINED
#define SkPDFFormXObject_DEFINED

#include "src/pdf/SkPDFTypes.h"

#include <memory>

class SkMatrix;
class SkPDFDocument;
class SkStreamAsset;

SkPDFIndirectReference SkPDFMakeFormXObject(SkPDFDocument* doc,
                                            std::unique_ptr<SkStreamAsset> content,
                                            SkPDFParentTreeKey structParentsKey,
                                            std::unique_ptr<SkPDFArray> mediaBox,
                                            std::unique_ptr<SkPDFObject> resourceDict,
                                            const SkMatrix& inverseTransform,
                                            const char* colorSpace);
#endif
