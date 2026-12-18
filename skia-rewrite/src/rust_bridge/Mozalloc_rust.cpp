/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/ports/SkMemory_mozalloc.cpp

#include "include/core/SkTypes.h"
#include "include/private/SkMalloc.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include "mozilla/mozalloc.h"
#include "mozilla/mozalloc_abort.h"
#include "mozilla/mozalloc_oom.h"
#include "mozilla/mozmemory.h"

#include <cstdlib>

void sk_abort_no_print() {
    mozalloc_abort(skia_rs_fontconfig_opt_mozalloc_abort_message());
}

void sk_out_of_memory(void) {
    SkDEBUGFAIL("sk_out_of_memory");
    mozalloc_handle_oom(0);
}

void sk_free(void* p) {
    free(p);
}

void* sk_realloc_throw(void* addr, size_t size) {
    return moz_xrealloc(addr, size);
}

void* sk_malloc_flags(size_t size, unsigned flags) {
    switch (skia_rs_fontconfig_opt_mozalloc_select_action(flags)) {
        case 3:  // XCalloc
            return moz_xcalloc(size, 1);
        case 2:  // Calloc
            return calloc(size, 1);
        case 1:  // XMalloc
            return moz_xmalloc(size);
        case 0:  // Malloc
        default:
            return malloc(size);
    }
}

size_t sk_malloc_good_size(size_t size) {
    return skia_rs_fontconfig_opt_mozalloc_good_size(size, malloc_good_size(size));
}
