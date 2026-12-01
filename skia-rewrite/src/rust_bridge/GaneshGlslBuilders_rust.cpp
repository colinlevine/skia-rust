/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.7 C++/Rust FFI bridge (Part 1 of 3):
// Replaces 11 C++ files:
//   src/gpu/ganesh/glsl/GrGLSLBlend.cpp
//   src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.cpp
//   src/gpu/ganesh/glsl/GrGLSLProgramBuilder.cpp
//   src/gpu/ganesh/glsl/GrGLSLProgramDataManager.cpp
//   src/gpu/ganesh/glsl/GrGLSLShaderBuilder.cpp
//   src/gpu/ganesh/glsl/GrGLSLUniformHandler.cpp
//   src/gpu/ganesh/glsl/GrGLSLVarying.cpp
//   src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.cpp
//   src/gpu/ganesh/GrSPIRVUniformHandler.cpp
//   src/gpu/ganesh/GrSPIRVVaryingHandler.cpp
//   src/gpu/ganesh/GrUniformDataManager.cpp

#include "include/core/SkBlendMode.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkHalf.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/Blend.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrResourceHandle.h"
#include "src/gpu/ganesh/GrSPIRVUniformHandler.h"
#include "src/gpu/ganesh/GrSPIRVVaryingHandler.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrUniformDataManager.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/glsl/GrGLSLBlend.h"
#include "src/gpu/ganesh/glsl/GrGLSLColorSpaceXformHelper.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLGLSL.h"
#include "src/sksl/SkSLString.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);

struct FfiColorGamutXformInput {
    bool apply_unpremul;
    bool apply_src_tf;
    int32_t src_tf_type;
    const char* src_tf_uniform;
    const char* src_tf_mangled;
    bool apply_dst_tf;
    int32_t dst_tf_type;
    const char* dst_tf_uniform;
    const char* dst_tf_mangled;
    bool apply_src_ootf;
    const char* src_ootf_uniform;
    const char* src_ootf_mangled;
    bool apply_dst_ootf;
    const char* dst_ootf_uniform;
    const char* dst_ootf_mangled;
    bool apply_gamut_xform;
    const char* gamut_xform_uniform;
    const char* gamut_xform_mangled;
    bool apply_premul;
    const char* wrapper_mangled;
    const char* src_color;
};

using EmitHelperFuncCb = void (*)(uint8_t ret_type,
                                  const uint8_t* mangled_name,
                                  size_t mangled_len,
                                  const uint8_t* arg_name,
                                  size_t arg_name_len,
                                  uint8_t arg_type,
                                  const uint8_t* body,
                                  size_t body_len,
                                  void* ctx);

struct FfiDstColorPlan {
    bool add_fb_fetch_feature;
    bool set_primary_color_is_in_out;
    bool use_last_frag_color;
};

struct FfiRuntimeUniformEntry {
    int32_t ty;
    int32_t count;
    size_t offset;
};

struct FfiRuntimeUniformDispatch {
    size_t handle_index;
    int32_t ty;
    int32_t count;
    size_t offset;
};

using RuntimeUniformDispatchCb = void (*)(const FfiRuntimeUniformDispatch*, size_t, void*);

extern "C" {
int32_t skia_rs_ganesh_glsl_blend_key(int32_t mode);
bool skia_rs_ganesh_glsl_blend_uniform_type(int32_t mode, uint8_t* out_sksl_type);
size_t skia_rs_ganesh_glsl_blend_uniform_data(int32_t mode, float* out_vals);
void skia_rs_ganesh_glsl_blend_expression(int32_t mode,
                                          const char* src_color,
                                          const char* dst_color,
                                          const char* blend_uni_name,
                                          BytesOutCb cb,
                                          void* ctx);

bool skia_rs_ganesh_glsl_add_feature(uint32_t* mask,
                                     uint32_t feature_bit,
                                     const char* ext_name,
                                     BytesOutCb cb,
                                     void* ctx);
void skia_rs_ganesh_glsl_compile_layout_qualifiers(const char* const* in_params,
                                                   size_t in_count,
                                                   const char* const* out_params,
                                                   size_t out_count,
                                                   BytesOutCb cb,
                                                   void* ctx);
void skia_rs_ganesh_glsl_format_function_decl(uint8_t return_type,
                                              const char* mangled_name,
                                              const char* const* arg_decls,
                                              size_t arg_count,
                                              BytesOutCb cb,
                                              void* ctx);
void skia_rs_ganesh_glsl_format_texture_lookup(const char* sampler,
                                               const char* coord,
                                               uint16_t swizzle_key,
                                               BytesOutCb cb,
                                               void* ctx);
void skia_rs_ganesh_glsl_format_input_load(const char* input,
                                           uint16_t swizzle_key,
                                           BytesOutCb cb,
                                           void* ctx);
void skia_rs_ganesh_glsl_format_texture_lookup_and_blend(const char* dst,
                                                         int32_t mode,
                                                         const char* xformed_lookup,
                                                         BytesOutCb cb,
                                                         void* ctx);
void skia_rs_ganesh_glsl_emit_color_gamut_xform(const FfiColorGamutXformInput* input,
                                                EmitHelperFuncCb func_cb,
                                                BytesOutCb call_cb,
                                                void* ctx);
void skia_rs_ganesh_glsl_dst_color_plan(bool fb_fetch_support,
                                        bool fb_fetch_needs_custom_output,
                                        FfiDstColorPlan* out_plan,
                                        BytesOutCb code_cb,
                                        void* ctx);
bool skia_rs_ganesh_glsl_should_enable_adv_blend_eq(uint8_t equation,
                                                    bool must_enable_adv_blend_eqs);
void skia_rs_ganesh_glsl_emit_normalized_sk_position(const char* dev_pos,
                                                     uint8_t dev_pos_type,
                                                     bool snap_to_pixel_centers,
                                                     BytesOutCb cb,
                                                     void* ctx);

void skia_rs_ganesh_glsl_mangle_suffix(int32_t stage_index,
                                       const int32_t* substage_indices,
                                       size_t substage_count,
                                       BytesOutCb cb,
                                       void* ctx);
void skia_rs_ganesh_glsl_name_variable(uint8_t prefix,
                                       const char* name,
                                       bool mangle,
                                       int32_t stage_index,
                                       const int32_t* substage_indices,
                                       size_t substage_count,
                                       BytesOutCb cb,
                                       void* ctx);
void skia_rs_ganesh_glsl_invoke_fp(const char* func_name,
                                   bool is_blend_function,
                                   bool has_coords_param,
                                   const char* input_color,
                                   const char* dest_color,
                                   const char* coords,
                                   BytesOutCb cb,
                                   void* ctx);
void skia_rs_ganesh_glsl_emit_dst_texture_coords(int32_t tex_type,
                                                 int32_t origin,
                                                 const char* coords_uni_name,
                                                 bool debug_comment,
                                                 BytesOutCb cb,
                                                 void* ctx);
bool skia_rs_ganesh_glsl_check_sampler_counts(int32_t num_fragment_samplers,
                                              int32_t max_fragment_samplers);

bool skia_rs_ganesh_glsl_use_flat_interpolation(int32_t interpolation,
                                                bool prefer_flat,
                                                bool flat_support);
uint32_t skia_rs_ganesh_glsl_spirv_get_ubo_offset(uint32_t* current_offset,
                                                  uint8_t sksl_type,
                                                  int32_t array_count);
uint32_t skia_rs_ganesh_glsl_spirv_get_rt_flip_offset(uint32_t current_offset);
uint8_t skia_rs_ganesh_glsl_spirv_uniform_prefix(const char* name);
void skia_rs_ganesh_glsl_spirv_sampler_layout(int32_t descriptor_set,
                                              int32_t sampler_index,
                                              BytesOutCb cb,
                                              void* ctx);
void skia_rs_ganesh_glsl_spirv_uniform_block(int32_t descriptor_set,
                                             int32_t binding,
                                             const char* body,
                                             BytesOutCb cb,
                                             void* ctx);
void skia_rs_ganesh_glsl_spirv_assign_locations(const uint8_t* types,
                                                const int32_t* array_counts,
                                                size_t count,
                                                int32_t* out_locations);

void skia_rs_ganesh_glsl_sk_matrix_to_col_major(const float* m9_in, float* m9_out);
int32_t skia_rs_ganesh_glsl_copy_uniforms(uint8_t* dest,
                                          const uint8_t* src,
                                          int32_t num_uniforms,
                                          uint8_t uniform_type,
                                          bool write_16bit);
void skia_rs_ganesh_glsl_write_uniform_array(uint8_t* dest,
                                             const uint8_t* src,
                                             int32_t n,
                                             int32_t array_count,
                                             uint8_t uniform_type,
                                             bool write_16bit);
void skia_rs_ganesh_glsl_write_uniform_matrices(uint8_t* dest,
                                                const uint8_t* src,
                                                int32_t n,
                                                int32_t array_count,
                                                uint8_t uniform_type,
                                                bool write_16bit);
void skia_rs_ganesh_glsl_plan_runtime_uniforms(const FfiRuntimeUniformEntry* entries,
                                               size_t entry_count,
                                               const bool* specialized,
                                               size_t specialized_count,
                                               RuntimeUniformDispatchCb cb,
                                               void* ctx);
}  // extern "C"

void append_to_skstring(const uint8_t* ptr, size_t len, void* ctx) {
    static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
}

void append_to_stdstring(const uint8_t* ptr, size_t len, void* ctx) {
    static_cast<std::string*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
}

}  // namespace

// ============================================================================
// 1. GrGLSLBlend.cpp
// ============================================================================

namespace GrGLSLBlend {

std::string BlendExpression(const GrProcessor* processor,
                            GrGLSLUniformHandler* uniformHandler,
                            GrGLSLProgramDataManager::UniformHandle* blendUniform,
                            const char* srcColor,
                            const char* dstColor,
                            SkBlendMode mode) {
    uint8_t skslTypeRaw = 0;
    const char* blendUniName = nullptr;
    if (skia_rs_ganesh_glsl_blend_uniform_type(static_cast<int32_t>(mode), &skslTypeRaw)) {
        SkSLType skslType = static_cast<SkSLType>(skslTypeRaw);
        *blendUniform = uniformHandler->addUniform(
                processor, kFragment_GrShaderFlag, skslType, "blend", &blendUniName);
    }
    std::string out;
    skia_rs_ganesh_glsl_blend_expression(static_cast<int32_t>(mode),
                                         srcColor,
                                         dstColor,
                                         blendUniName,
                                         append_to_stdstring,
                                         &out);
    return out;
}

int BlendKey(SkBlendMode mode) {
    return skia_rs_ganesh_glsl_blend_key(static_cast<int32_t>(mode));
}

void SetBlendModeUniformData(const GrGLSLProgramDataManager& pdman,
                             GrGLSLProgramDataManager::UniformHandle blendUniform,
                             SkBlendMode mode) {
    float vals[4] = {};
    size_t count = skia_rs_ganesh_glsl_blend_uniform_data(static_cast<int32_t>(mode), vals);
    switch (count) {
        case 0:
            break;
        case 1:
            pdman.set1f(blendUniform, vals[0]);
            break;
        case 2:
            pdman.set2f(blendUniform, vals[0], vals[1]);
            break;
        case 3:
            pdman.set3f(blendUniform, vals[0], vals[1], vals[2]);
            break;
        case 4:
            pdman.set4f(blendUniform, vals[0], vals[1], vals[2], vals[3]);
            break;
    }
}

}  // namespace GrGLSLBlend

// ============================================================================
// 2. GrGLSLShaderBuilder.cpp
// ============================================================================

GrGLSLShaderBuilder::GrGLSLShaderBuilder(GrGLSLProgramBuilder* program)
        : fProgramBuilder(program)
        , fInputs(GrGLSLProgramBuilder::kVarsPerBlock)
        , fOutputs(GrGLSLProgramBuilder::kVarsPerBlock)
        , fFeaturesAddedMask(0)
        , fCodeIndex(kCode)
        , fFinalized(false)
        , fTmpVariableCounter(0) {
    for (int i = 0; i <= kCode; i++) {
        fShaderStrings.push_back();
    }
    this->main() = "void main() {";
}

void GrGLSLShaderBuilder::declAppend(const GrShaderVar& var) {
    SkString tempDecl;
    var.appendDecl(fProgramBuilder->shaderCaps(), &tempDecl);
    this->codeAppendf("%s;", tempDecl.c_str());
}

void GrGLSLShaderBuilder::declareGlobal(const GrShaderVar& v) {
    v.appendDecl(this->getProgramBuilder()->shaderCaps(), &this->definitions());
    this->definitions().append(";");
}

SkString GrGLSLShaderBuilder::getMangledFunctionName(const char* baseName) {
    return fProgramBuilder->nameVariable(/*prefix=*/'\0', baseName);
}

void GrGLSLShaderBuilder::appendFunctionDecl(SkSLType returnType,
                                             const char* mangledName,
                                             SkSpan<const GrShaderVar> args) {
    std::vector<SkString> declStrings(args.size());
    std::vector<const char*> declPtrs(args.size());
    for (size_t i = 0; i < args.size(); ++i) {
        args[i].appendDecl(fProgramBuilder->shaderCaps(), &declStrings[i]);
        declPtrs[i] = declStrings[i].c_str();
    }
    skia_rs_ganesh_glsl_format_function_decl(static_cast<uint8_t>(returnType),
                                             mangledName,
                                             declPtrs.empty() ? nullptr : declPtrs.data(),
                                             declPtrs.size(),
                                             append_to_skstring,
                                             &this->functions());
}

void GrGLSLShaderBuilder::emitFunction(SkSLType returnType,
                                       const char* mangledName,
                                       SkSpan<const GrShaderVar> args,
                                       const char* body) {
    this->appendFunctionDecl(returnType, mangledName, args);
    this->functions().appendf(" {\n%s}\n\n", body);
}

void GrGLSLShaderBuilder::emitFunction(const char* declaration, const char* body) {
    this->functions().appendf("%s {\n%s}\n\n", declaration, body);
}

void GrGLSLShaderBuilder::emitFunctionPrototype(SkSLType returnType,
                                                const char* mangledName,
                                                SkSpan<const GrShaderVar> args) {
    this->appendFunctionDecl(returnType, mangledName, args);
    this->functions().append(";\n");
}

void GrGLSLShaderBuilder::emitFunctionPrototype(const char* declaration) {
    this->functions().appendf("%s\n", declaration);
}

void GrGLSLShaderBuilder::appendTextureLookup(SkString* out,
                                              SamplerHandle samplerHandle,
                                              const char* coordName) const {
    const char* sampler = fProgramBuilder->samplerVariable(samplerHandle);
    skgpu::Swizzle swizzle = fProgramBuilder->samplerSwizzle(samplerHandle);
    skia_rs_ganesh_glsl_format_texture_lookup(
            sampler, coordName, swizzle.asKey(), append_to_skstring, out);
}

void GrGLSLShaderBuilder::appendTextureLookup(SamplerHandle samplerHandle,
                                              const char* coordName,
                                              GrGLSLColorSpaceXformHelper* colorXformHelper) {
    SkString lookup;
    this->appendTextureLookup(&lookup, samplerHandle, coordName);
    this->appendColorGamutXform(lookup.c_str(), colorXformHelper);
}

void GrGLSLShaderBuilder::appendTextureLookupAndBlend(
        const char* dst,
        SkBlendMode mode,
        SamplerHandle samplerHandle,
        const char* coordName,
        GrGLSLColorSpaceXformHelper* colorXformHelper) {
    SkString lookup;
    this->appendTextureLookup(&lookup, samplerHandle, coordName);
    SkString xformed;
    this->appendColorGamutXform(&xformed, lookup.c_str(), colorXformHelper);
    skia_rs_ganesh_glsl_format_texture_lookup_and_blend(
            dst, static_cast<int32_t>(mode), xformed.c_str(), append_to_skstring, &this->code());
}

void GrGLSLShaderBuilder::appendInputLoad(SamplerHandle samplerHandle) {
    const char* input = fProgramBuilder->inputSamplerVariable(samplerHandle);
    skgpu::Swizzle swizzle = fProgramBuilder->inputSamplerSwizzle(samplerHandle);
    skia_rs_ganesh_glsl_format_input_load(
            input, swizzle.asKey(), append_to_skstring, &this->code());
}

void GrGLSLShaderBuilder::appendColorGamutXform(SkString* out,
                                                const char* srcColor,
                                                GrGLSLColorSpaceXformHelper* colorXformHelper) {
    if (!colorXformHelper || colorXformHelper->isNoop()) {
        *out = srcColor;
        return;
    }

    GrGLSLUniformHandler* uniformHandler = fProgramBuilder->uniformHandler();

    SkString srcTFMangled =
            colorXformHelper->applySrcTF() ? this->getMangledFunctionName("src_tf") : SkString();
    SkString dstTFMangled =
            colorXformHelper->applyDstTF() ? this->getMangledFunctionName("dst_tf") : SkString();
    SkString srcOOTFMangled = colorXformHelper->applySrcOOTF()
                                      ? this->getMangledFunctionName("src_ootf")
                                      : SkString();
    SkString dstOOTFMangled = colorXformHelper->applyDstOOTF()
                                      ? this->getMangledFunctionName("dst_ootf")
                                      : SkString();
    SkString gamutMangled = colorXformHelper->applyGamutXform()
                                    ? this->getMangledFunctionName("gamut_xform")
                                    : SkString();
    SkString wrapperMangled = this->getMangledFunctionName("color_xform");

    FfiColorGamutXformInput ffiInput{};
    ffiInput.apply_unpremul = colorXformHelper->applyUnpremul();
    ffiInput.apply_src_tf = colorXformHelper->applySrcTF();
    ffiInput.src_tf_type =
            ffiInput.apply_src_tf ? static_cast<int32_t>(colorXformHelper->srcTFType()) : 0;
    ffiInput.src_tf_uniform =
            ffiInput.apply_src_tf ? uniformHandler->getUniformCStr(colorXformHelper->srcTFUniform())
                                  : "";
    ffiInput.src_tf_mangled = srcTFMangled.c_str();
    ffiInput.apply_dst_tf = colorXformHelper->applyDstTF();
    ffiInput.dst_tf_type =
            ffiInput.apply_dst_tf ? static_cast<int32_t>(colorXformHelper->dstTFType()) : 0;
    ffiInput.dst_tf_uniform =
            ffiInput.apply_dst_tf ? uniformHandler->getUniformCStr(colorXformHelper->dstTFUniform())
                                  : "";
    ffiInput.dst_tf_mangled = dstTFMangled.c_str();
    ffiInput.apply_src_ootf = colorXformHelper->applySrcOOTF();
    ffiInput.src_ootf_uniform = ffiInput.apply_src_ootf
                                        ? uniformHandler->getUniformCStr(
                                                  colorXformHelper->srcOOTFUniform())
                                        : "";
    ffiInput.src_ootf_mangled = srcOOTFMangled.c_str();
    ffiInput.apply_dst_ootf = colorXformHelper->applyDstOOTF();
    ffiInput.dst_ootf_uniform = ffiInput.apply_dst_ootf
                                        ? uniformHandler->getUniformCStr(
                                                  colorXformHelper->dstOOTFUniform())
                                        : "";
    ffiInput.dst_ootf_mangled = dstOOTFMangled.c_str();
    ffiInput.apply_gamut_xform = colorXformHelper->applyGamutXform();
    ffiInput.gamut_xform_uniform = ffiInput.apply_gamut_xform
                                           ? uniformHandler->getUniformCStr(
                                                     colorXformHelper->gamutXformUniform())
                                           : "";
    ffiInput.gamut_xform_mangled = gamutMangled.c_str();
    ffiInput.apply_premul = colorXformHelper->applyPremul();
    ffiInput.wrapper_mangled = wrapperMangled.c_str();
    ffiInput.src_color = srcColor;

    struct EmitCtx {
        GrGLSLShaderBuilder* builder;
        SkString* outCall;
    } ctx{this, out};

    auto funcCb = [](uint8_t retType,
                     const uint8_t* mangledName,
                     size_t mangledLen,
                     const uint8_t* argName,
                     size_t argNameLen,
                     uint8_t argType,
                     const uint8_t* body,
                     size_t bodyLen,
                     void* userCtx) {
        auto* c = static_cast<EmitCtx*>(userCtx);
        SkString mName(reinterpret_cast<const char*>(mangledName), mangledLen);
        SkString aName(reinterpret_cast<const char*>(argName), argNameLen);
        SkString bodyStr(reinterpret_cast<const char*>(body), bodyLen);
        const GrShaderVar argVar(aName.c_str(), static_cast<SkSLType>(argType));
        c->builder->emitFunction(static_cast<SkSLType>(retType),
                                 mName.c_str(),
                                 SkSpan(&argVar, 1),
                                 bodyStr.c_str());
    };

    auto callCb = [](const uint8_t* ptr, size_t len, void* userCtx) {
        auto* c = static_cast<EmitCtx*>(userCtx);
        c->outCall->append(reinterpret_cast<const char*>(ptr), len);
    };

    skia_rs_ganesh_glsl_emit_color_gamut_xform(&ffiInput, funcCb, callCb, &ctx);
}

void GrGLSLShaderBuilder::appendColorGamutXform(const char* srcColor,
                                                GrGLSLColorSpaceXformHelper* colorXformHelper) {
    SkString xform;
    this->appendColorGamutXform(&xform, srcColor, colorXformHelper);
    this->codeAppend(xform.c_str());
}

bool GrGLSLShaderBuilder::addFeature(uint32_t featureBit, const char* extensionName) {
    return skia_rs_ganesh_glsl_add_feature(
            &fFeaturesAddedMask, featureBit, extensionName, append_to_skstring, &this->extensions());
}

void GrGLSLShaderBuilder::appendDecls(const VarArray& vars, SkString* out) const {
    for (const auto& v : vars.items()) {
        v.appendDecl(fProgramBuilder->shaderCaps(), out);
        out->append(";\n");
    }
}

void GrGLSLShaderBuilder::addLayoutQualifier(const char* param, InterfaceQualifier interface) {
    SkASSERT(fProgramBuilder->shaderCaps()->fGLSLGeneration >= SkSL::GLSLGeneration::k330 ||
             fProgramBuilder->shaderCaps()->mustEnableAdvBlendEqs());
    fLayoutParams[interface].push_back() = param;
}

void GrGLSLShaderBuilder::compileAndAppendLayoutQualifiers() {
    std::vector<const char*> inPtrs;
    inPtrs.reserve(fLayoutParams[kIn_InterfaceQualifier].size());
    for (const auto& s : fLayoutParams[kIn_InterfaceQualifier]) {
        inPtrs.push_back(s.c_str());
    }
    std::vector<const char*> outPtrs;
    outPtrs.reserve(fLayoutParams[kOut_InterfaceQualifier].size());
    for (const auto& s : fLayoutParams[kOut_InterfaceQualifier]) {
        outPtrs.push_back(s.c_str());
    }
    skia_rs_ganesh_glsl_compile_layout_qualifiers(inPtrs.empty() ? nullptr : inPtrs.data(),
                                                  inPtrs.size(),
                                                  outPtrs.empty() ? nullptr : outPtrs.data(),
                                                  outPtrs.size(),
                                                  append_to_skstring,
                                                  &this->layoutQualifiers());
}

void GrGLSLShaderBuilder::finalize(uint32_t visibility) {
    SkASSERT(!fFinalized);
    this->compileAndAppendLayoutQualifiers();
    SkASSERT(visibility);
    fProgramBuilder->appendUniformDecls((GrShaderFlags)visibility, &this->uniforms());
    this->appendDecls(fInputs, &this->inputs());
    this->appendDecls(fOutputs, &this->outputs());
    this->onFinalize();
    this->code().append("}");

    for (int i = 0; i <= fCodeIndex; i++) {
        fCompilerString.append(fShaderStrings[i].c_str(), fShaderStrings[i].size());
    }

    fFinalized = true;
}

// ============================================================================
// 3. GrGLSLFragmentShaderBuilder.cpp
// ============================================================================

GrGLSLFragmentShaderBuilder::GrGLSLFragmentShaderBuilder(GrGLSLProgramBuilder* program)
        : GrGLSLShaderBuilder(program) {}

const char* GrGLSLFragmentShaderBuilder::dstColor() {
    SkDEBUGCODE(fHasReadDstColorThisStage_DebugOnly = true;)

    const GrShaderCaps* shaderCaps = fProgramBuilder->shaderCaps();
    FfiDstColorPlan plan{};
    SkString emitted;
    skia_rs_ganesh_glsl_dst_color_plan(shaderCaps->fFBFetchSupport,
                                       shaderCaps->fFBFetchNeedsCustomOutput,
                                       &plan,
                                       append_to_skstring,
                                       &emitted);
    if (plan.add_fb_fetch_feature) {
        this->addFeature(1 << kFramebufferFetch_GLSLPrivateFeature,
                         shaderCaps->fFBFetchExtensionString);
    }
    if (plan.set_primary_color_is_in_out) {
        fPrimaryColorIsInOut = true;
    }
    if (!emitted.isEmpty()) {
        this->codeAppend(emitted.c_str(), emitted.size());
    }
    return plan.use_last_frag_color ? "sk_LastFragColor" : kDstColorName;
}

void GrGLSLFragmentShaderBuilder::enableAdvancedBlendEquationIfNeeded(
        skgpu::BlendEquation equation) {
    SkASSERT(skgpu::BlendEquationIsAdvanced(equation));

    if (skia_rs_ganesh_glsl_should_enable_adv_blend_eq(
                static_cast<uint8_t>(equation),
                fProgramBuilder->shaderCaps()->mustEnableAdvBlendEqs())) {
        this->addFeature(1 << kBlendEquationAdvanced_GLSLPrivateFeature,
                         "GL_KHR_blend_equation_advanced");
        this->addLayoutQualifier("blend_support_all_equations", kOut_InterfaceQualifier);
    }
}

void GrGLSLFragmentShaderBuilder::enableSecondaryOutput() {
    SkASSERT(!fHasSecondaryOutput);
    fHasSecondaryOutput = true;
    const GrShaderCaps& caps = *fProgramBuilder->shaderCaps();
    if (const char* extension = caps.fSecondaryOutputExtensionString) {
        this->addFeature(1 << kBlendFuncExtended_GLSLPrivateFeature, extension);
    }

    if (caps.mustDeclareFragmentShaderOutput()) {
        fOutputs.emplace_back(DeclaredSecondaryColorOutputName(),
                              SkSLType::kHalf4,
                              GrShaderVar::TypeModifier::Out);
        fProgramBuilder->finalizeFragmentSecondaryColor(fOutputs.back());
    }
}

const char* GrGLSLFragmentShaderBuilder::getPrimaryColorOutputName() const {
    return DeclaredColorOutputName();
}

bool GrGLSLFragmentShaderBuilder::primaryColorOutputIsInOut() const {
    return fPrimaryColorIsInOut;
}

const char* GrGLSLFragmentShaderBuilder::getSecondaryColorOutputName() const {
    if (this->hasSecondaryOutput()) {
        return (fProgramBuilder->shaderCaps()->mustDeclareFragmentShaderOutput())
                       ? DeclaredSecondaryColorOutputName()
                       : "sk_SecondaryFragColor";
    }
    return nullptr;
}

GrSurfaceOrigin GrGLSLFragmentShaderBuilder::getSurfaceOrigin() const {
    return fProgramBuilder->origin();
}

void GrGLSLFragmentShaderBuilder::onFinalize() {
    fProgramBuilder->varyingHandler()->getFragDecls(&this->inputs(), &this->outputs());
}

// ============================================================================
// 4. GrGLSLVertexGeoBuilder.cpp
// ============================================================================

void GrGLSLVertexGeoBuilder::emitNormalizedSkPosition(SkString* out,
                                                      const char* devPos,
                                                      SkSLType devPosType) {
    skia_rs_ganesh_glsl_emit_normalized_sk_position(
            devPos,
            static_cast<uint8_t>(devPosType),
            this->getProgramBuilder()->snapVerticesToPixelCenters(),
            append_to_skstring,
            out);
}

void GrGLSLVertexBuilder::onFinalize() {
    if (this->getProgramBuilder()->hasPointSize()) {
        this->codeAppend("sk_PointSize = 1.0;");
    }
    fProgramBuilder->varyingHandler()->getVertexDecls(&this->inputs(), &this->outputs());
}

// ============================================================================
// 5. GrGLSLProgramBuilder.cpp
// ============================================================================

const int GrGLSLProgramBuilder::kVarsPerBlock = 8;

GrGLSLProgramBuilder::GrGLSLProgramBuilder(const GrProgramDesc& desc,
                                           const GrProgramInfo& programInfo)
        : fVS(this)
        , fFS(this)
        , fDesc(desc)
        , fProgramInfo(programInfo)
        , fNumFragmentSamplers(0) {}

GrGLSLProgramBuilder::~GrGLSLProgramBuilder() = default;

void GrGLSLProgramBuilder::addFeature(GrShaderFlags shaders,
                                      uint32_t featureBit,
                                      const char* extensionName) {
    if (shaders & kVertex_GrShaderFlag) {
        fVS.addFeature(featureBit, extensionName);
    }
    if (shaders & kFragment_GrShaderFlag) {
        fFS.addFeature(featureBit, extensionName);
    }
}

bool GrGLSLProgramBuilder::emitAndInstallProcs() {
    SkString inputColor;
    SkString inputCoverage;
    if (!this->emitAndInstallPrimProc(&inputColor, &inputCoverage)) {
        return false;
    }
    if (!this->emitAndInstallDstTexture()) {
        return false;
    }
    if (!this->emitAndInstallFragProcs(&inputColor, &inputCoverage)) {
        return false;
    }
    if (!this->emitAndInstallXferProc(inputColor, inputCoverage)) {
        return false;
    }
    fGPImpl->emitTransformCode(&fVS, this->uniformHandler());

    return this->checkSamplerCounts();
}

bool GrGLSLProgramBuilder::emitAndInstallPrimProc(SkString* outputColor, SkString* outputCoverage) {
    const GrGeometryProcessor& geomProc = this->geometryProcessor();

    this->advanceStage();
    this->nameExpression(outputColor, "outputColor");
    this->nameExpression(outputCoverage, "outputCoverage");

    SkASSERT(!fUniformHandles.fRTAdjustmentUni.isValid());
    fUniformHandles.fRTAdjustmentUni = this->uniformHandler()->addUniform(
            nullptr, kVertex_GrShaderFlag, SkSLType::kFloat4, SkSL::Compiler::RTADJUST_NAME);

#if defined(SK_DEBUG)
    fFS.codeAppendf("// Stage %d, %s\n", fStageIndex, geomProc.name());
    fVS.codeAppendf("// Primitive Processor %s\n", geomProc.name());
#endif

    SkASSERT(!fGPImpl);
    fGPImpl = geomProc.makeProgramImpl(*this->shaderCaps());

    AutoSTArray<4, SamplerHandle> texSamplers(geomProc.numTextureSamplers());
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        SkString name;
        name.printf("TextureSampler_%d", i);
        const auto& sampler = geomProc.textureSampler(i);
        texSamplers[i] = this->emitSampler(sampler.backendFormat(),
                                           sampler.samplerState(),
                                           sampler.swizzle(),
                                           name.c_str());
        if (!texSamplers[i].isValid()) {
            return false;
        }
    }

    GrGeometryProcessor::ProgramImpl::EmitArgs args(&fVS,
                                                    &fFS,
                                                    this->varyingHandler(),
                                                    this->uniformHandler(),
                                                    this->shaderCaps(),
                                                    geomProc,
                                                    outputColor->c_str(),
                                                    outputCoverage->c_str(),
                                                    texSamplers.get());
    std::tie(fFPCoordsMap, fLocalCoordsVar) = fGPImpl->emitCode(args, this->pipeline());

    SkDEBUGCODE(verify(geomProc);)

    return true;
}

bool GrGLSLProgramBuilder::emitAndInstallFragProcs(SkString* color, SkString* coverage) {
    int fpCount = this->pipeline().numFragmentProcessors();
    SkASSERT(fFPImpls.empty());
    fFPImpls.reserve(fpCount);
    for (int i = 0; i < fpCount; ++i) {
        SkString* inOut = this->pipeline().isColorFragmentProcessor(i) ? color : coverage;
        SkString output;
        const GrFragmentProcessor& fp = this->pipeline().getFragmentProcessor(i);
        fFPImpls.push_back(fp.makeProgramImpl());
        output = this->emitRootFragProc(fp, *fFPImpls.back(), *inOut, output);
        if (output.isEmpty()) {
            return false;
        }
        *inOut = std::move(output);
    }
    return true;
}

bool GrGLSLProgramBuilder::emitTextureSamplersForFPs(const GrFragmentProcessor& fp,
                                                     GrFragmentProcessor::ProgramImpl& impl,
                                                     int* samplerIndex) {
    bool ok = true;
    fp.visitWithImpls(
            [&](const GrFragmentProcessor& fp, GrFragmentProcessor::ProgramImpl& impl) {
                if (const GrTextureEffect* te = fp.asTextureEffect()) {
                    SkString name = SkStringPrintf("TextureSampler_%d", *samplerIndex);
                    *samplerIndex += 1;

                    GrSamplerState samplerState = te->samplerState();
                    const GrBackendFormat& format = te->view().proxy()->backendFormat();
                    skgpu::Swizzle swizzle = te->view().swizzle();
                    SamplerHandle handle =
                            this->emitSampler(format, samplerState, swizzle, name.c_str());
                    if (!handle.isValid()) {
                        ok = false;
                        return;
                    }
                    static_cast<GrTextureEffect::Impl&>(impl).setSamplerHandle(handle);
                }
            },
            impl);

    return ok;
}

std::string GrGLSLProgramBuilder::invokeFP(const GrFragmentProcessor& fp,
                                           const GrFragmentProcessor::ProgramImpl& impl,
                                           const char* inputColor,
                                           const char* destColor,
                                           const char* coords) const {
    std::string out;
    skia_rs_ganesh_glsl_invoke_fp(impl.functionName(),
                                  fp.isBlendFunction(),
                                  this->fragmentProcessorHasCoordsParam(&fp),
                                  inputColor,
                                  destColor,
                                  coords,
                                  append_to_stdstring,
                                  &out);
    return out;
}

SkString GrGLSLProgramBuilder::emitRootFragProc(const GrFragmentProcessor& fp,
                                                GrFragmentProcessor::ProgramImpl& impl,
                                                const SkString& input,
                                                SkString output) {
    SkASSERT(input.size());

    this->advanceStage();
    this->nameExpression(&output, "output");
    fFS.codeAppendf("half4 %s;", output.c_str());
    int samplerIndex = 0;
    if (!this->emitTextureSamplersForFPs(fp, impl, &samplerIndex)) {
        return {};
    }

    this->writeFPFunction(fp, impl);

    fFS.codeAppendf(
            "%s = %s;",
            output.c_str(),
            this->invokeFP(fp, impl, input.c_str(), "half4(1)", fLocalCoordsVar.c_str()).c_str());

    SkDEBUGCODE(verify(fp);)

    return output;
}

void GrGLSLProgramBuilder::writeChildFPFunctions(const GrFragmentProcessor& fp,
                                                 GrFragmentProcessor::ProgramImpl& impl) {
    fSubstageIndices.push_back(0);
    for (int i = 0; i < impl.numChildProcessors(); ++i) {
        GrFragmentProcessor::ProgramImpl* childImpl = impl.childProcessor(i);
        if (!childImpl) {
            continue;
        }

        const GrFragmentProcessor* childFP = fp.childProcessor(i);
        SkASSERT(childFP);

        this->writeFPFunction(*childFP, *childImpl);
        ++fSubstageIndices.back();
    }
    fSubstageIndices.pop_back();
}

void GrGLSLProgramBuilder::writeFPFunction(const GrFragmentProcessor& fp,
                                           GrFragmentProcessor::ProgramImpl& impl) {
    constexpr const char* kDstColor = "_dst";
    const char* const inputColor = fp.isBlendFunction() ? "_src" : "_input";
    const char* sampleCoords = "_coords";
    fFS.nextStage();

    std::array<GrShaderVar, 3> params;
    int numParams = 0;

    params[numParams++] = GrShaderVar(inputColor, SkSLType::kHalf4);

    if (fp.isBlendFunction()) {
        params[numParams++] = GrShaderVar(kDstColor, SkSLType::kHalf4);
    }

    auto fpCoordsIter = fFPCoordsMap.find(&fp);
    if (fpCoordsIter == fFPCoordsMap.end()) {
        if (fp.usesSampleCoords()) {
            params[numParams++] = GrShaderVar(sampleCoords, SkSLType::kFloat2);
        }
    } else if (fpCoordsIter->second.hasCoordsParam) {
        params[numParams++] = GrShaderVar(sampleCoords, SkSLType::kFloat2);
    } else {
        GrShaderVar varying = fpCoordsIter->second.coordsVarying;

        switch (varying.getType()) {
            case SkSLType::kVoid:
                SkASSERT(!fp.usesSampleCoordsDirectly());
                break;
            case SkSLType::kFloat2:
                sampleCoords = varying.getName().c_str();
                break;
            case SkSLType::kFloat3:
                fFS.codeAppendf("float2 %s = %s.xy / %s.z;\n",
                                sampleCoords,
                                varying.getName().c_str(),
                                varying.getName().c_str());
                break;
            default:
                SkDEBUGFAILF("Unexpected varying type for coord: %s %d\n",
                             varying.getName().c_str(),
                             (int)varying.getType());
                break;
        }
    }

    SkASSERT(numParams <= (int)std::size(params));

    this->writeChildFPFunctions(fp, impl);
    GrFragmentProcessor::ProgramImpl::EmitArgs args(&fFS,
                                                    this->uniformHandler(),
                                                    this->shaderCaps(),
                                                    fp,
                                                    inputColor,
                                                    kDstColor,
                                                    sampleCoords);

    impl.emitCode(args);
    impl.setFunctionName(fFS.getMangledFunctionName(args.fFp.name()));

    fFS.emitFunction(SkSLType::kHalf4,
                     impl.functionName(),
                     SkSpan(params).first(numParams),
                     fFS.code().c_str());
    fFS.deleteStage();
}

bool GrGLSLProgramBuilder::emitAndInstallDstTexture() {
    fDstTextureOrigin = kTopLeft_GrSurfaceOrigin;

    const GrSurfaceProxyView& dstView = this->pipeline().dstProxyView();
    if (this->pipeline().usesDstTexture()) {
        GrTextureProxy* dstTextureProxy = dstView.asTextureProxy();
        SkASSERT(dstTextureProxy);
        const skgpu::Swizzle& swizzle = dstView.swizzle();
        fDstTextureSamplerHandle = this->emitSampler(
                dstTextureProxy->backendFormat(), GrSamplerState(), swizzle, "DstTextureSampler");
        if (!fDstTextureSamplerHandle.isValid()) {
            return false;
        }
        fDstTextureOrigin = dstView.origin();
        SkASSERT(dstTextureProxy->textureType() != GrTextureType::kExternal);

        const char* dstTextureCoordsName;
        fUniformHandles.fDstTextureCoordsUni = this->uniformHandler()->addUniform(
                /*owner=*/nullptr,
                kFragment_GrShaderFlag,
                SkSLType::kHalf4,
                "DstTextureCoords",
                &dstTextureCoordsName);

        bool debugComment = false;
#if defined(SK_DEBUG)
        debugComment = true;
#endif
        SkString coordCode;
        skia_rs_ganesh_glsl_emit_dst_texture_coords(
                static_cast<int32_t>(dstTextureProxy->textureType()),
                static_cast<int32_t>(fDstTextureOrigin),
                dstTextureCoordsName,
                debugComment,
                append_to_skstring,
                &coordCode);
        fFS.codeAppend(coordCode.c_str(), coordCode.size());

        const char* dstColor = fFS.dstColor();
        SkString dstColorDecl = SkStringPrintf("half4 %s;", dstColor);
        fFS.definitionAppend(dstColorDecl.c_str());
        fFS.codeAppendf("%s = ", dstColor);
        fFS.appendTextureLookup(fDstTextureSamplerHandle, "_dstTexCoord");
        fFS.codeAppend(";\n");
    } else if (this->pipeline().usesDstInputAttachment()) {
        const skgpu::Swizzle& swizzle = dstView.swizzle();
        fDstTextureSamplerHandle = this->emitInputSampler(swizzle, "DstTextureInput");
        if (!fDstTextureSamplerHandle.isValid()) {
            return false;
        }
#if defined(SK_DEBUG)
        fFS.codeAppend("// Read color from input attachment\n");
#endif
        const char* dstColor = fFS.dstColor();
        SkString dstColorDecl = SkStringPrintf("half4 %s;", dstColor);
        fFS.definitionAppend(dstColorDecl.c_str());
        fFS.codeAppendf("%s = ", dstColor);
        fFS.appendInputLoad(fDstTextureSamplerHandle);
        fFS.codeAppend(";\n");
    }

    return true;
}

bool GrGLSLProgramBuilder::emitAndInstallXferProc(const SkString& colorIn,
                                                  const SkString& coverageIn) {
    this->advanceStage();

    SkASSERT(!fXPImpl);
    const GrXferProcessor& xp = this->pipeline().getXferProcessor();
    fXPImpl = xp.makeProgramImpl();

    if (xp.hasSecondaryOutput()) {
        fFS.enableSecondaryOutput();
    }

    SkString openBrace;
#if defined(SK_DEBUG)
    openBrace.printf("{ // Xfer Processor: %s\n", xp.name());
#else
    openBrace.printf("{\n");
#endif
    fFS.codeAppend(openBrace.c_str());

    SkString finalInColor = colorIn.size() ? colorIn : SkString("float4(1)");

    GrXferProcessor::ProgramImpl::EmitArgs args(
            &fFS,
            this->uniformHandler(),
            this->shaderCaps(),
            xp,
            finalInColor.c_str(),
            coverageIn.size() ? coverageIn.c_str() : "float4(1)",
            fFS.getPrimaryColorOutputName(),
            fFS.getSecondaryColorOutputName(),
            fDstTextureSamplerHandle,
            fDstTextureOrigin,
            this->pipeline().writeSwizzle(),
            fProgramInfo.doesWriteStencil());
    fXPImpl->emitCode(args);

    SkDEBUGCODE(verify(xp);)
    fFS.codeAppend("}");
    return true;
}

GrGLSLProgramBuilder::SamplerHandle GrGLSLProgramBuilder::emitSampler(
        const GrBackendFormat& backendFormat,
        GrSamplerState state,
        const skgpu::Swizzle& swizzle,
        const char* name) {
    ++fNumFragmentSamplers;
    return this->uniformHandler()->addSampler(
            backendFormat, state, swizzle, name, this->shaderCaps());
}

GrGLSLProgramBuilder::SamplerHandle GrGLSLProgramBuilder::emitInputSampler(
        const skgpu::Swizzle& swizzle, const char* name) {
    return this->uniformHandler()->addInputSampler(swizzle, name);
}

bool GrGLSLProgramBuilder::checkSamplerCounts() {
    const GrShaderCaps& shaderCaps = *this->shaderCaps();
    if (!skia_rs_ganesh_glsl_check_sampler_counts(fNumFragmentSamplers,
                                                  shaderCaps.fMaxFragmentSamplers)) {
        GrCapsDebugf(this->caps(), "Program would use too many fragment samplers\n");
        return false;
    }
    return true;
}

#ifdef SK_DEBUG
void GrGLSLProgramBuilder::verify(const GrGeometryProcessor& geomProc) {
    SkASSERT(!fFS.fHasReadDstColorThisStage_DebugOnly);
}

void GrGLSLProgramBuilder::verify(const GrFragmentProcessor& fp) {
    SkASSERT(fp.willReadDstColor() == fFS.fHasReadDstColorThisStage_DebugOnly);
}

void GrGLSLProgramBuilder::verify(const GrXferProcessor& xp) {
    SkASSERT(xp.willReadDstColor() == fFS.fHasReadDstColorThisStage_DebugOnly);
}
#endif

SkString GrGLSLProgramBuilder::getMangleSuffix() const {
    SkASSERT(fStageIndex >= 0);
    SkString suffix;
    skia_rs_ganesh_glsl_mangle_suffix(fStageIndex,
                                      fSubstageIndices.empty() ? nullptr : fSubstageIndices.data(),
                                      fSubstageIndices.size(),
                                      append_to_skstring,
                                      &suffix);
    return suffix;
}

SkString GrGLSLProgramBuilder::nameVariable(char prefix, const char* name, bool mangle) {
    SkString out;
    skia_rs_ganesh_glsl_name_variable(static_cast<uint8_t>(prefix),
                                      name,
                                      mangle,
                                      fStageIndex,
                                      fSubstageIndices.empty() ? nullptr : fSubstageIndices.data(),
                                      fSubstageIndices.size(),
                                      append_to_skstring,
                                      &out);
    return out;
}

void GrGLSLProgramBuilder::nameExpression(SkString* output, const char* baseName) {
    if (output->isEmpty()) {
        *output = this->nameVariable(/*prefix=*/'\0', baseName);
    }
}

void GrGLSLProgramBuilder::appendUniformDecls(GrShaderFlags visibility, SkString* out) const {
    this->uniformHandler()->appendUniformDecls(visibility, out);
}

void GrGLSLProgramBuilder::addRTFlipUniform(const char* name) {
    SkASSERT(!fUniformHandles.fRTFlipUni.isValid());
    GrGLSLUniformHandler* uniformHandler = this->uniformHandler();
    fUniformHandles.fRTFlipUni = uniformHandler->internalAddUniformArray(
            nullptr, kFragment_GrShaderFlag, SkSLType::kFloat2, name, false, 0, nullptr);
}

bool GrGLSLProgramBuilder::fragmentProcessorHasCoordsParam(const GrFragmentProcessor* fp) const {
    auto iter = fFPCoordsMap.find(fp);
    return (iter != fFPCoordsMap.end()) ? iter->second.hasCoordsParam : fp->usesSampleCoords();
}

void GrGLSLProgramBuilder::finalizeShaders() {
    this->varyingHandler()->finalize();
    fVS.finalize(kVertex_GrShaderFlag);
    fFS.finalize(kFragment_GrShaderFlag);
}

// ============================================================================
// 6. GrGLSLUniformHandler.cpp
// ============================================================================

GrShaderVar GrGLSLUniformHandler::getUniformMapping(const GrProcessor& owner,
                                                    SkString rawName) const {
    for (int i = this->numUniforms() - 1; i >= 0; i--) {
        const UniformInfo& u = this->uniform(i);
        if (u.fOwner == &owner && u.fRawName == rawName) {
            return u.fVariable;
        }
    }
    return GrShaderVar();
}

GrShaderVar GrGLSLUniformHandler::liftUniformToVertexShader(const GrProcessor& owner,
                                                            SkString rawName) {
    for (int i = this->numUniforms() - 1; i >= 0; i--) {
        UniformInfo& u = this->uniform(i);
        if (u.fOwner == &owner && u.fRawName == rawName) {
            u.fVisibility |= kVertex_GrShaderFlag;
            return u.fVariable;
        }
    }
    return GrShaderVar();
}

// ============================================================================
// 7. GrGLSLVarying.cpp
// ============================================================================

void GrGLSLVaryingHandler::addPassThroughAttribute(const GrShaderVar& vsVar,
                                                   const char* output,
                                                   Interpolation interpolation) {
    SkASSERT(vsVar.getType() != SkSLType::kVoid);
    GrGLSLVarying v(vsVar.getType());
    this->addVarying(vsVar.c_str(), &v, interpolation);
    fProgramBuilder->fVS.codeAppendf("%s = %s;", v.vsOut(), vsVar.c_str());
    fProgramBuilder->fFS.codeAppendf("%s = %s;", output, v.fsIn());
}

void GrGLSLVaryingHandler::addVarying(const char* name,
                                      GrGLSLVarying* varying,
                                      Interpolation interpolation) {
    SkASSERT(SkSLTypeIsFloatType(varying->type()) || Interpolation::kMustBeFlat == interpolation);
    VaryingInfo& v = fVaryings.push_back();

    SkASSERT(varying);
    SkASSERT(SkSLType::kVoid != varying->fType);
    v.fType = varying->fType;
    const GrShaderCaps& caps = *fProgramBuilder->shaderCaps();
    v.fIsFlat = skia_rs_ganesh_glsl_use_flat_interpolation(
            static_cast<int32_t>(interpolation),
            caps.fPreferFlatInterpolation,
            caps.fFlatInterpolationSupport);
    v.fVsOut = fProgramBuilder->nameVariable('v', name);
    v.fVisibility = kNone_GrShaderFlags;
    if (varying->isInVertexShader()) {
        varying->fVsOut = v.fVsOut.c_str();
        v.fVisibility |= kVertex_GrShaderFlag;
    }
    if (varying->isInFragmentShader()) {
        varying->fFsIn = v.fVsOut.c_str();
        v.fVisibility |= kFragment_GrShaderFlag;
    }
}

void GrGLSLVaryingHandler::emitAttributes(const GrGeometryProcessor& gp) {
    for (auto attr : gp.vertexAttributes()) {
        this->addAttribute(attr.asShaderVar());
    }
    for (auto attr : gp.instanceAttributes()) {
        this->addAttribute(attr.asShaderVar());
    }
}

void GrGLSLVaryingHandler::addAttribute(const GrShaderVar& var) {
    SkASSERT(GrShaderVar::TypeModifier::In == var.getTypeModifier());
    for (const GrShaderVar& attr : fVertexInputs.items()) {
        if (attr.getName().equals(var.getName())) {
            return;
        }
    }
    fVertexInputs.push_back(var);
}

void GrGLSLVaryingHandler::setNoPerspective() {
    const GrShaderCaps& caps = *fProgramBuilder->shaderCaps();
    if (!caps.fNoPerspectiveInterpolationSupport) {
        return;
    }
    if (const char* extension = caps.noperspectiveInterpolationExtensionString()) {
        int bit = 1 << GrGLSLShaderBuilder::kNoPerspectiveInterpolation_GLSLPrivateFeature;
        fProgramBuilder->fVS.addFeature(bit, extension);
        fProgramBuilder->fFS.addFeature(bit, extension);
    }
    fDefaultInterpolationModifier = "noperspective";
}

void GrGLSLVaryingHandler::finalize() {
    for (const VaryingInfo& v : fVaryings.items()) {
        const char* modifier = v.fIsFlat ? "flat" : fDefaultInterpolationModifier;
        if (v.fVisibility & kVertex_GrShaderFlag) {
            fVertexOutputs.emplace_back(v.fVsOut,
                                        v.fType,
                                        GrShaderVar::TypeModifier::Out,
                                        GrShaderVar::kNonArray,
                                        SkString(),
                                        SkString(modifier));
        }
        if (v.fVisibility & kFragment_GrShaderFlag) {
            const char* fsIn = v.fVsOut.c_str();
            fFragInputs.emplace_back(SkString(fsIn),
                                     v.fType,
                                     GrShaderVar::TypeModifier::In,
                                     GrShaderVar::kNonArray,
                                     SkString(),
                                     SkString(modifier));
        }
    }
    this->onFinalize();
}

void GrGLSLVaryingHandler::appendDecls(const VarArray& vars, SkString* out) const {
    for (const GrShaderVar& varying : vars.items()) {
        varying.appendDecl(fProgramBuilder->shaderCaps(), out);
        out->append(";");
    }
}

void GrGLSLVaryingHandler::getVertexDecls(SkString* inputDecls, SkString* outputDecls) const {
    this->appendDecls(fVertexInputs, inputDecls);
    this->appendDecls(fVertexOutputs, outputDecls);
}

void GrGLSLVaryingHandler::getFragDecls(SkString* inputDecls, SkString* outputDecls) const {
    SkASSERT(SkSL::GLSLGeneration::k110 != fProgramBuilder->shaderCaps()->fGLSLGeneration ||
             fFragOutputs.empty());
    this->appendDecls(fFragInputs, inputDecls);
    this->appendDecls(fFragOutputs, outputDecls);
}

// ============================================================================
// 8. GrSPIRVUniformHandler.cpp
// ============================================================================

static constexpr int kSPIRVUniformBinding = 0;
static constexpr size_t kSPIRVUniformsPerBlock = 8;

GrSPIRVUniformHandler::GrSPIRVUniformHandler(GrGLSLProgramBuilder* program)
        : INHERITED(program)
        , fUniforms(kSPIRVUniformsPerBlock)
        , fSamplers(kSPIRVUniformsPerBlock) {}

const GrShaderVar& GrSPIRVUniformHandler::getUniformVariable(UniformHandle u) const {
    return fUniforms.item(u.toIndex()).fVariable;
}

const char* GrSPIRVUniformHandler::getUniformCStr(UniformHandle u) const {
    return fUniforms.item(u.toIndex()).fVariable.getName().c_str();
}

GrGLSLUniformHandler::UniformHandle GrSPIRVUniformHandler::internalAddUniformArray(
        const GrProcessor* owner,
        uint32_t visibility,
        SkSLType type,
        const char* name,
        bool mangleName,
        int arrayCount,
        const char** outName) {
    char prefix = static_cast<char>(skia_rs_ganesh_glsl_spirv_uniform_prefix(name));
    SkString resolvedName = fProgramBuilder->nameVariable(prefix, name, mangleName);

    uint32_t offset = skia_rs_ganesh_glsl_spirv_get_ubo_offset(
            &fCurrentUBOOffset, static_cast<uint8_t>(type), arrayCount);
    SkString layoutQualifier;
    layoutQualifier.appendf("offset = %d", static_cast<int>(offset));

    SPIRVUniformInfo tempInfo;
    tempInfo.fVariable = GrShaderVar{std::move(resolvedName),
                                     type,
                                     GrShaderVar::TypeModifier::None,
                                     arrayCount,
                                     std::move(layoutQualifier),
                                     SkString()};

    tempInfo.fVisibility = visibility;
    tempInfo.fOwner = owner;
    tempInfo.fRawName = SkString(name);
    tempInfo.fUBOOffset = offset;

    fUniforms.push_back(tempInfo);

    if (outName) {
        *outName = fUniforms.back().fVariable.c_str();
    }
    return GrGLSLUniformHandler::UniformHandle(fUniforms.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrSPIRVUniformHandler::addSampler(
        const GrBackendFormat& backendFormat,
        GrSamplerState,
        const skgpu::Swizzle& swizzle,
        const char* name,
        const GrShaderCaps* caps) {
    SkASSERT(name && strlen(name));

    SkString mangleName = fProgramBuilder->nameVariable('u', name, /*mangle=*/true);
    SkString layoutQualifier;
    skia_rs_ganesh_glsl_spirv_sampler_layout(
            kSamplerTextureDescriptorSet, fSamplers.count(), append_to_skstring, &layoutQualifier);

    SPIRVUniformInfo& uniformInfo = fSamplers.emplace_back();
    uniformInfo.fVariable =
            GrShaderVar{std::move(mangleName),
                        SkSLCombinedSamplerTypeForTextureType(backendFormat.textureType()),
                        GrShaderVar::TypeModifier::None,
                        GrShaderVar::kNonArray,
                        std::move(layoutQualifier),
                        SkString()};

    uniformInfo.fVisibility = kFragment_GrShaderFlag;
    uniformInfo.fOwner = nullptr;
    uniformInfo.fRawName = SkString(name);
    uniformInfo.fUBOOffset = 0;

    fSamplerSwizzles.push_back(swizzle);
    SkASSERT(fSamplerSwizzles.size() == fSamplers.count());

    return GrGLSLUniformHandler::SamplerHandle(fSamplers.count() - 1);
}

const char* GrSPIRVUniformHandler::samplerVariable(
        GrGLSLUniformHandler::SamplerHandle handle) const {
    return fSamplers.item(handle.toIndex()).fVariable.getName().c_str();
}

skgpu::Swizzle GrSPIRVUniformHandler::samplerSwizzle(
        GrGLSLUniformHandler::SamplerHandle handle) const {
    return fSamplerSwizzles[handle.toIndex()];
}

void GrSPIRVUniformHandler::appendUniformDecls(GrShaderFlags visibility, SkString* out) const {
    for (const SPIRVUniformInfo& sampler : fSamplers.items()) {
        if (sampler.fVisibility & visibility) {
            sampler.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";\n");
        }
    }
    SkString uniformsString;
    for (const UniformInfo& uniform : fUniforms.items()) {
        if (uniform.fVisibility & visibility) {
            uniform.fVariable.appendDecl(fProgramBuilder->shaderCaps(), &uniformsString);
            uniformsString.append(";\n");
        }
    }
    skia_rs_ganesh_glsl_spirv_uniform_block(kUniformDescriptorSet,
                                            kSPIRVUniformBinding,
                                            uniformsString.c_str(),
                                            append_to_skstring,
                                            out);
}

uint32_t GrSPIRVUniformHandler::getRTFlipOffset() const {
    return skia_rs_ganesh_glsl_spirv_get_rt_flip_offset(fCurrentUBOOffset);
}

// ============================================================================
// 9. GrSPIRVVaryingHandler.cpp
// ============================================================================

static void spirv_finalize_var_array(GrSPIRVVaryingHandler::VarArray& vars) {
    const int count = vars.count();
    if (count == 0) {
        return;
    }
    std::vector<uint8_t> types(count);
    std::vector<int32_t> arrayCounts(count);
    int idx = 0;
    for (const GrShaderVar& var : vars.items()) {
        types[idx] = static_cast<uint8_t>(var.getType());
        arrayCounts[idx] = var.isArray() ? var.getArrayCount() : 0;
        ++idx;
    }
    std::vector<int32_t> locations(count);
    skia_rs_ganesh_glsl_spirv_assign_locations(
            types.data(), arrayCounts.data(), static_cast<size_t>(count), locations.data());
    idx = 0;
    for (GrShaderVar& var : vars.items()) {
        SkString location;
        location.appendf("location = %d", locations[idx]);
        var.addLayoutQualifier(location.c_str());
        ++idx;
    }
}

void GrSPIRVVaryingHandler::onFinalize() {
    spirv_finalize_var_array(fVertexInputs);
    spirv_finalize_var_array(fVertexOutputs);
    spirv_finalize_var_array(fFragInputs);
    spirv_finalize_var_array(fFragOutputs);
}

// ============================================================================
// 10. GrGLSLProgramDataManager.cpp
// ============================================================================

void GrGLSLProgramDataManager::setSkMatrix(UniformHandle u, const SkMatrix& matrix) const {
    float rowMajor[9];
    matrix.get9(rowMajor);
    float colMajor[9];
    skia_rs_ganesh_glsl_sk_matrix_to_col_major(rowMajor, colMajor);
    this->setMatrix3f(u, colMajor);
}

void GrGLSLProgramDataManager::setSkM44(UniformHandle u, const SkM44& matrix) const {
    this->setMatrix4f(u, SkMatrixPriv::M44ColMajor(matrix));
}

void GrGLSLProgramDataManager::setRuntimeEffectUniforms(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms,
        SkSpan<const UniformHandle> handles,
        SkSpan<const Specialized> specialized,
        const void* src) const {
    SkASSERT(uniforms.empty() || src);
    SkASSERT(specialized.empty() || specialized.size() == uniforms.size());
    SkASSERT(!specialized.empty() || handles.size() == uniforms.size());

    std::vector<FfiRuntimeUniformEntry> entries(uniforms.size());
    for (size_t i = 0; i < uniforms.size(); ++i) {
        entries[i] = {static_cast<int32_t>(uniforms[i].type), uniforms[i].count, uniforms[i].offset};
    }
    std::unique_ptr<bool[]> specArr;
    if (!specialized.empty()) {
        specArr = std::make_unique<bool[]>(specialized.size());
        for (size_t i = 0; i < specialized.size(); ++i) {
            specArr[i] = (specialized[i] == Specialized::kYes);
        }
    }

    struct DispatchCtx {
        const GrGLSLProgramDataManager* pdman;
        SkSpan<const UniformHandle> handles;
        const void* src;
    } ctx{this, handles, src};

    auto cb = [](const FfiRuntimeUniformDispatch* plan, size_t count, void* userCtx) {
        auto* c = static_cast<DispatchCtx*>(userCtx);
        using Type = SkRuntimeEffect::Uniform::Type;
        for (size_t i = 0; i < count; ++i) {
            const auto& d = plan[i];
            const auto h = c->handles[d.handle_index];
            const float* fdata = SkTAddOffset<const float>(c->src, d.offset);
            const int* idata = SkTAddOffset<const int>(c->src, d.offset);
            switch (static_cast<Type>(d.ty)) {
                case Type::kFloat:    c->pdman->set1fv(h, d.count, fdata); break;
                case Type::kFloat2:   c->pdman->set2fv(h, d.count, fdata); break;
                case Type::kFloat3:   c->pdman->set3fv(h, d.count, fdata); break;
                case Type::kFloat4:   c->pdman->set4fv(h, d.count, fdata); break;
                case Type::kFloat2x2: c->pdman->setMatrix2fv(h, d.count, fdata); break;
                case Type::kFloat3x3: c->pdman->setMatrix3fv(h, d.count, fdata); break;
                case Type::kFloat4x4: c->pdman->setMatrix4fv(h, d.count, fdata); break;
                case Type::kInt:      c->pdman->set1iv(h, d.count, idata); break;
                case Type::kInt2:     c->pdman->set2iv(h, d.count, idata); break;
                case Type::kInt3:     c->pdman->set3iv(h, d.count, idata); break;
                case Type::kInt4:     c->pdman->set4iv(h, d.count, idata); break;
                default:
                    SkDEBUGFAIL("Unsupported uniform type");
                    break;
            }
        }
    };

    skia_rs_ganesh_glsl_plan_runtime_uniforms(entries.empty() ? nullptr : entries.data(),
                                              entries.size(),
                                              specArr.get(),
                                              specialized.size(),
                                              cb,
                                              &ctx);
}

// ============================================================================
// 11. GrUniformDataManager.cpp
// ============================================================================

static_assert(sizeof(int32_t) == 4);
static_assert(sizeof(float) == 4);
static_assert(sizeof(short) == 2);
static_assert(sizeof(SkHalf) == 2);

GrUniformDataManager::GrUniformDataManager(uint32_t uniformCount, uint32_t uniformSize)
        : fUniformSize(uniformSize), fUniformsDirty(false) {
    fUniformData.reset(uniformSize);
    if (uniformSize > 0) {
        memset(fUniformData.get(), 0, uniformSize);
    }
    fUniforms.push_back_n(uniformCount);
}

void* GrUniformDataManager::getBufferPtrAndMarkDirty(const Uniform& uni) const {
    fUniformsDirty = true;
    return static_cast<char*>(fUniformData.get()) + uni.fOffset;
}

int GrUniformDataManager::copyUniforms(void* dest,
                                       const void* src,
                                       int numUniforms,
                                       SkSLType uniformType) const {
    return skia_rs_ganesh_glsl_copy_uniforms(static_cast<uint8_t*>(dest),
                                             static_cast<const uint8_t*>(src),
                                             numUniforms,
                                             static_cast<uint8_t>(uniformType),
                                             fWrite16BitUniforms);
}

template <int N, SkSLType FullType, SkSLType HalfType>
void GrUniformDataManager::set(UniformHandle u, const void* v) const {
    const Uniform& uni = fUniforms[u.toIndex()];
    SkASSERT(uni.type() == FullType || uni.type() == HalfType);
    SkASSERT(GrShaderVar::kNonArray == uni.fArrayCount);
    void* buffer = this->getBufferPtrAndMarkDirty(uni);
    this->copyUniforms(buffer, v, N, uni.type());
}

template <int N, SkSLType FullType, SkSLType HalfType>
void GrUniformDataManager::setv(UniformHandle u, int arrayCount, const void* v) const {
    const Uniform& uni = fUniforms[u.toIndex()];
    SkASSERT(uni.type() == FullType || uni.type() == HalfType);
    SkASSERT(arrayCount > 0);
    SkASSERT(arrayCount <= uni.fArrayCount ||
             (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

    void* buffer = this->getBufferPtrAndMarkDirty(uni);
    skia_rs_ganesh_glsl_write_uniform_array(static_cast<uint8_t*>(buffer),
                                            static_cast<const uint8_t*>(v),
                                            N,
                                            arrayCount,
                                            static_cast<uint8_t>(uni.type()),
                                            fWrite16BitUniforms);
}

template <int N, SkSLType FullType, SkSLType HalfType>
inline void GrUniformDataManager::setMatrices(UniformHandle u,
                                              int arrayCount,
                                              const float matrices[]) const {
    const Uniform& uni = fUniforms[u.toIndex()];
    SkASSERT(uni.type() == FullType || uni.type() == HalfType);
    SkASSERT(arrayCount > 0);
    SkASSERT(arrayCount <= uni.fArrayCount ||
             (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

    void* buffer = this->getBufferPtrAndMarkDirty(uni);
    skia_rs_ganesh_glsl_write_uniform_matrices(static_cast<uint8_t*>(buffer),
                                               reinterpret_cast<const uint8_t*>(matrices),
                                               N,
                                               arrayCount,
                                               static_cast<uint8_t>(uni.type()),
                                               fWrite16BitUniforms);
}

void GrUniformDataManager::set1i(UniformHandle u, int32_t i0) const {
    this->set<1, SkSLType::kInt, SkSLType::kShort>(u, &i0);
}
void GrUniformDataManager::set1iv(UniformHandle u, int arrayCount, const int32_t v[]) const {
    this->setv<1, SkSLType::kInt, SkSLType::kShort>(u, arrayCount, v);
}
void GrUniformDataManager::set1f(UniformHandle u, float v0) const {
    this->set<1, SkSLType::kFloat, SkSLType::kHalf>(u, &v0);
}
void GrUniformDataManager::set1fv(UniformHandle u, int arrayCount, const float v[]) const {
    this->setv<1, SkSLType::kFloat, SkSLType::kHalf>(u, arrayCount, v);
}
void GrUniformDataManager::set2i(UniformHandle u, int32_t i0, int32_t i1) const {
    int32_t v[2] = {i0, i1};
    this->set<2, SkSLType::kInt2, SkSLType::kShort2>(u, v);
}
void GrUniformDataManager::set2iv(UniformHandle u, int arrayCount, const int32_t v[]) const {
    this->setv<2, SkSLType::kInt2, SkSLType::kShort2>(u, arrayCount, v);
}
void GrUniformDataManager::set2f(UniformHandle u, float v0, float v1) const {
    float v[2] = {v0, v1};
    this->set<2, SkSLType::kFloat2, SkSLType::kHalf2>(u, v);
}
void GrUniformDataManager::set2fv(UniformHandle u, int arrayCount, const float v[]) const {
    this->setv<2, SkSLType::kFloat2, SkSLType::kHalf2>(u, arrayCount, v);
}
void GrUniformDataManager::set3i(UniformHandle u, int32_t i0, int32_t i1, int32_t i2) const {
    int32_t v[3] = {i0, i1, i2};
    this->set<3, SkSLType::kInt3, SkSLType::kShort3>(u, v);
}
void GrUniformDataManager::set3iv(UniformHandle u, int arrayCount, const int32_t v[]) const {
    this->setv<3, SkSLType::kInt3, SkSLType::kShort3>(u, arrayCount, v);
}
void GrUniformDataManager::set3f(UniformHandle u, float v0, float v1, float v2) const {
    float v[3] = {v0, v1, v2};
    this->set<3, SkSLType::kFloat3, SkSLType::kHalf3>(u, v);
}
void GrUniformDataManager::set3fv(UniformHandle u, int arrayCount, const float v[]) const {
    this->setv<3, SkSLType::kFloat3, SkSLType::kHalf3>(u, arrayCount, v);
}
void GrUniformDataManager::set4i(
        UniformHandle u, int32_t i0, int32_t i1, int32_t i2, int32_t i3) const {
    int32_t v[4] = {i0, i1, i2, i3};
    this->set<4, SkSLType::kInt4, SkSLType::kShort4>(u, v);
}
void GrUniformDataManager::set4iv(UniformHandle u, int arrayCount, const int32_t v[]) const {
    this->setv<4, SkSLType::kInt4, SkSLType::kShort4>(u, arrayCount, v);
}
void GrUniformDataManager::set4f(
        UniformHandle u, float v0, float v1, float v2, float v3) const {
    float v[4] = {v0, v1, v2, v3};
    this->set<4, SkSLType::kFloat4, SkSLType::kHalf4>(u, v);
}
void GrUniformDataManager::set4fv(UniformHandle u, int arrayCount, const float v[]) const {
    this->setv<4, SkSLType::kFloat4, SkSLType::kHalf4>(u, arrayCount, v);
}
void GrUniformDataManager::setMatrix2f(UniformHandle u, const float matrix[]) const {
    this->setMatrices<2, SkSLType::kFloat2x2, SkSLType::kHalf2x2>(u, 1, matrix);
}
void GrUniformDataManager::setMatrix2fv(UniformHandle u, int arrayCount, const float m[]) const {
    this->setMatrices<2, SkSLType::kFloat2x2, SkSLType::kHalf2x2>(u, arrayCount, m);
}
void GrUniformDataManager::setMatrix3f(UniformHandle u, const float matrix[]) const {
    this->setMatrices<3, SkSLType::kFloat3x3, SkSLType::kHalf3x3>(u, 1, matrix);
}
void GrUniformDataManager::setMatrix3fv(UniformHandle u, int arrayCount, const float m[]) const {
    this->setMatrices<3, SkSLType::kFloat3x3, SkSLType::kHalf3x3>(u, arrayCount, m);
}
void GrUniformDataManager::setMatrix4f(UniformHandle u, const float matrix[]) const {
    this->setMatrices<4, SkSLType::kFloat4x4, SkSLType::kHalf4x4>(u, 1, matrix);
}
void GrUniformDataManager::setMatrix4fv(UniformHandle u, int arrayCount, const float m[]) const {
    this->setMatrices<4, SkSLType::kFloat4x4, SkSLType::kHalf4x4>(u, arrayCount, m);
}
