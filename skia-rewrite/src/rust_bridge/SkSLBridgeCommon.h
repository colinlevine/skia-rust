/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#pragma once

#include "src/rust_bridge/gen/skia_rs_sksl_core.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/ir/SkSLLayout.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>

namespace SkSL {
struct Program;
struct ShaderCaps;
namespace Analysis {
struct SpecializationInfo;
}  // namespace Analysis
}  // namespace SkSL

namespace skia_rs_sksl {

constexpr uint32_t kInvalidId = ~uint32_t{0};

// Mode flags controlling backend-specific metadata in the unified SkSL IR lowerer.
constexpr uint32_t kLowerGlsl  = 1u << 0;
constexpr uint32_t kLowerStage = 1u << 1;
constexpr uint32_t kLowerMetal = 1u << 2;
constexpr uint32_t kLowerSpirv = 1u << 3;
constexpr uint32_t kLowerWgsl  = 1u << 4;

inline const uint8_t* sv_ptr(std::string_view sv) {
    return reinterpret_cast<const uint8_t*>(sv.data());
}

inline std::string_view sv_from_raw(const uint8_t* ptr, size_t len) {
    return (ptr && len > 0) ? std::string_view(reinterpret_cast<const char*>(ptr), len)
                            : std::string_view();
}

inline void pack_cstr(const char* s, const uint8_t*& ptr, size_t& len) {
    if (s == nullptr) {
        ptr = nullptr;
        len = 0;
    } else {
        ptr = reinterpret_cast<const uint8_t*>(s);
        len = std::strlen(s);
    }
}

template <typename PosT = CgPosition>
inline PosT pack_pos(SkSL::Position p) {
    return p.valid() ? PosT{p.startOffset(), p.endOffset()} : PosT{-1, -1};
}

template <typename LayoutT = CgLayout>
inline LayoutT pack_layout(const SkSL::Layout& l) {
    return LayoutT{
        l.fFlags.value(),
        l.fLocation,
        l.fOffset,
        l.fBinding,
        l.fTexture,
        l.fSampler,
        l.fIndex,
        l.fSet,
        l.fBuiltin,
        l.fInputAttachmentIndex,
        l.fLocalSizeX,
        l.fLocalSizeY,
        l.fLocalSizeZ,
    };
}

struct StreamErrorCtx {
    SkSL::OutputStream* out;
    SkSL::ErrorReporter* errors;
};

inline void on_stream_output(void* ctx, const uint8_t* ptr, size_t len) {
    if (len > 0) {
        static_cast<StreamErrorCtx*>(ctx)->out->write(ptr, len);
    }
}

inline void on_report_error(void* ctx,
                            int32_t start_offset,
                            int32_t end_offset,
                            const uint8_t* msg_ptr,
                            size_t msg_len) {
    SkSL::Position pos =
            start_offset < 0 ? SkSL::Position() : SkSL::Position::Range(start_offset, end_offset);
    static_cast<StreamErrorCtx*>(ctx)->errors->error(pos, sv_from_raw(msg_ptr, msg_len));
}

// Unified SkSL::Program -> Rust CodegenProgram lowerer (defined once in SkSLCore_rust.cpp).
void* LowerProgramForCodegen(const SkSL::Program& program,
                             const SkSL::ShaderCaps* caps,
                             const SkSL::Analysis::SpecializationInfo* specInfo,
                             uint32_t modeFlags);

struct ScopedCodegenProgram {
    void* ptr = nullptr;
    ScopedCodegenProgram(const SkSL::Program& program,
                         const SkSL::ShaderCaps* caps,
                         const SkSL::Analysis::SpecializationInfo* specInfo,
                         uint32_t modeFlags)
            : ptr(LowerProgramForCodegen(program, caps, specInfo, modeFlags)) {}
    ~ScopedCodegenProgram() { skia_rs_sksl_cg_program_free(ptr); }
    ScopedCodegenProgram(const ScopedCodegenProgram&) = delete;
    ScopedCodegenProgram& operator=(const ScopedCodegenProgram&) = delete;
};

}  // namespace skia_rs_sksl
