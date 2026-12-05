/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::PipelineStage::ConvertProgram` (backed by `skia-rs-sksl-glsl`).

#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"

#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_glsl.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"

#include <string>
#include <utility>

namespace {

using CB = SkSL::PipelineStage::Callbacks;

inline void emit_ret(void* ret_ctx, FfiReturnStringReceiver on_ret, const std::string& res) {
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

inline std::string str_arg(const uint8_t* p, size_t n) {
    return std::string(reinterpret_cast<const char*>(p), n);
}

void cb_get_main_name(void* ctx, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->getMainName());
}
void cb_get_mangled_name(void* ctx, const uint8_t* p, size_t n, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->getMangledName(str_arg(p, n).c_str()));
}
void cb_define_function(void* ctx, const uint8_t* dp, size_t dn, const uint8_t* bp, size_t bn, bool isMain) {
    static_cast<CB*>(ctx)->defineFunction(str_arg(dp, dn).c_str(), str_arg(bp, bn).c_str(), isMain);
}
void cb_declare_function(void* ctx, const uint8_t* p, size_t n) {
    static_cast<CB*>(ctx)->declareFunction(str_arg(p, n).c_str());
}
void cb_define_struct(void* ctx, const uint8_t* p, size_t n) {
    static_cast<CB*>(ctx)->defineStruct(str_arg(p, n).c_str());
}
void cb_declare_global(void* ctx, const uint8_t* p, size_t n) {
    static_cast<CB*>(ctx)->declareGlobal(str_arg(p, n).c_str());
}
void cb_declare_uniform(void* ctx, size_t declPtr, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->declareUniform(
            reinterpret_cast<const SkSL::VarDeclaration*>(declPtr)));
}
void cb_sample_shader(void* ctx, int32_t idx, const uint8_t* p, size_t n, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->sampleShader(idx, str_arg(p, n)));
}
void cb_sample_color_filter(void* ctx, int32_t idx, const uint8_t* p, size_t n, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->sampleColorFilter(idx, str_arg(p, n)));
}
void cb_sample_blender(void* ctx, int32_t idx, const uint8_t* sp, size_t sn, const uint8_t* dp, size_t dn,
                       void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->sampleBlender(idx, str_arg(sp, sn), str_arg(dp, dn)));
}
void cb_to_linear_srgb(void* ctx, const uint8_t* p, size_t n, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->toLinearSrgb(str_arg(p, n)));
}
void cb_from_linear_srgb(void* ctx, const uint8_t* p, size_t n, void* rc, FfiReturnStringReceiver ret) {
    emit_ret(rc, ret, static_cast<CB*>(ctx)->fromLinearSrgb(str_arg(p, n)));
}

}  // namespace

namespace SkSL::PipelineStage {

void ConvertProgram(const Program& program,
                    const char* sampleCoords,
                    const char* inputColor,
                    const char* destColor,
                    Callbacks* callbacks) {
    Analysis::SpecializationInfo specInfo;
    Analysis::FindFunctionsToSpecialize(program, &specInfo, [](const Variable& param) {
        return param.type().isEffectChild();
    });

    skia_rs_sksl::ScopedCodegenProgram rustProg(
            program, nullptr, &specInfo, skia_rs_sksl::kLowerStage);

    FfiPipelineStageConfig cfg{};
    skia_rs_sksl::pack_cstr(sampleCoords, cfg.sample_coords_ptr, cfg.sample_coords_len);
    skia_rs_sksl::pack_cstr(inputColor, cfg.input_color_ptr, cfg.input_color_len);
    skia_rs_sksl::pack_cstr(destColor, cfg.dest_color_ptr, cfg.dest_color_len);
    cfg.program_kind = static_cast<int8_t>(program.fConfig->fKind);

    FfiPipelineStageCallbacks cbs{
        callbacks,
        cb_get_main_name,
        cb_get_mangled_name,
        cb_define_function,
        cb_declare_function,
        cb_define_struct,
        cb_declare_global,
        cb_declare_uniform,
        cb_sample_shader,
        cb_sample_color_filter,
        cb_sample_blender,
        cb_to_linear_srgb,
        cb_from_linear_srgb,
    };

    skia_rs_sksl_stage_convert(rustProg.ptr, &cfg, &cbs);
}

}  // namespace SkSL::PipelineStage
