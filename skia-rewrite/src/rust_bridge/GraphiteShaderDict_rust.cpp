/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing 2 C++ files under `src/gpu/graphite/`:
//   ShaderCodeDictionary.cpp
//   ShaderInfo.cpp

#include "include/core/SkMesh.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/gpu/BlendFormula.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/render/MeshRenderStep.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

using namespace skia_private;
using namespace SkKnownRuntimeEffects;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(skgpu::graphite::kBuiltInCodeSnippetIDCount == 87);
static_assert(skgpu::graphite::kFixedBlendIDOffset == 58);
static_assert(static_cast<int>(skgpu::graphite::BuiltInCodeSnippetID::kLast) <
              kSkiaBuiltInReservedCnt);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kTextureCopy) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kTextureSample) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kReadFromInput) == 3);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kFramebufferFetch) == 4);
static_assert(static_cast<int>(SkRuntimeEffect::Uniform::Type::kFloat) == 0);
static_assert(static_cast<int>(SkRuntimeEffect::Uniform::Type::kInt4) == 10);
static_assert(SkRuntimeEffect::Uniform::kHalfPrecision_Flag == 0x10);

namespace {

using BytesCallback = void (*)(void*, const uint8_t*, size_t);
using SamplerDescCallback = void (*)(void*, uint32_t, uint32_t, uint32_t);

struct RsBuiltinSnippetInfo {
    const uint8_t* name;
    size_t name_len;
    const uint8_t* static_fn;
    size_t static_fn_len;
    uint32_t requirement_flags;
    size_t num_uniforms;
    size_t num_samplers;
    int32_t num_children;
    uint8_t preamble_kind;
    uint8_t liftable_expr_kind;
    uint32_t liftable_expr_type;
    int32_t liftable_expr_interpolation;
};

struct RsUniformDesc {
    const uint8_t* name;
    size_t name_len;
    int8_t sksl_type;
    int32_t count;
    bool is_paint_color;
};

struct RsBlendInfo {
    uint8_t equation;
    uint8_t src_coeff;
    uint8_t dst_coeff;
    bool writes_color;
};

struct RsBindingReqs {
    uint32_t backend_api;
    uint8_t uniform_buffer_layout;
    uint8_t storage_buffer_layout;
    bool separate_texture_and_sampler_binding;
    bool use_push_constants_for_intrinsic_constants;
    bool compute_uses_distinct_idx_ranges_for_textures;
    int32_t uniforms_set_idx;
    int32_t texture_sampler_set_idx;
    int32_t input_attachment_set_idx;
    int32_t intrinsic_buffer_binding;
    int32_t combined_uniform_buffer_binding;
    int32_t storage_buffer_binding;
    int32_t max_fallback_texture_size;
};

static inline RsBindingReqs to_rs_binding_reqs(
        const skgpu::graphite::ResourceBindingRequirements& r) {
    return {
        static_cast<uint32_t>(r.fBackendApi),
        static_cast<uint8_t>(r.fUniformBufferLayout),
        static_cast<uint8_t>(r.fStorageBufferLayout),
        r.fSeparateTextureAndSamplerBinding,
        r.fUsePushConstantsForIntrinsicConstants,
        r.fComputeUsesDistinctIdxRangesForTextures,
        r.fUniformsSetIdx,
        r.fTextureSamplerSetIdx,
        r.fInputAttachmentSetIdx,
        r.fIntrinsicBufferBinding,
        r.fCombinedUniformBufferBinding,
        r.fStorageBufferBinding,
        r.fMaxFallbackTextureSize,
    };
}

static void assign_std_string(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<std::string*>(ctx);
    out->assign(reinterpret_cast<const char*>(ptr), len);
}

static void push_sampler_desc_cb(void* ctx, uint32_t desc, uint32_t fmt, uint32_t ext_msb) {
    auto* out = static_cast<TArray<skgpu::graphite::SamplerDesc>*>(ctx);
    out->push_back(skgpu::graphite::SamplerDesc(desc, fmt, ext_msb));
}

struct LabelsOutCtx {
    std::string* vs;
    std::string* fs;
    std::string* pipe;
};

static void set_vs_label_cb(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<LabelsOutCtx*>(ctx)->vs->assign(reinterpret_cast<const char*>(ptr), len);
}
static void set_fs_label_cb(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<LabelsOutCtx*>(ctx)->fs->assign(reinterpret_cast<const char*>(ptr), len);
}
static void set_pipe_label_cb(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<LabelsOutCtx*>(ctx)->pipe->assign(reinterpret_cast<const char*>(ptr), len);
}

}  // anonymous namespace

extern "C" {

// ShaderCodeDictionary
size_t skia_rs_graphite_shaders_builtin_count();
bool skia_rs_graphite_shaders_builtin_info(size_t idx,
                                           bool legacy_linear_inset,
                                           RsBuiltinSnippetInfo* out);
bool skia_rs_graphite_shaders_builtin_uniform(size_t snippet_idx,
                                              size_t uniform_idx,
                                              RsUniformDesc* out);
bool skia_rs_graphite_shaders_builtin_sampler(size_t snippet_idx,
                                              size_t sampler_idx,
                                              const uint8_t** out_ptr,
                                              size_t* out_len);
int8_t skia_rs_graphite_shaders_uniform_type_to_sksl_type(int32_t raw_type, uint32_t flags);
bool skia_rs_graphite_shaders_known_rte_name(int32_t stable_key,
                                             const uint8_t** out_ptr,
                                             size_t* out_len);
uint32_t skia_rs_graphite_shaders_rte_requirement_flags(bool allow_shader,
                                                        bool allow_color_filter,
                                                        bool allow_blender,
                                                        bool all_passthrough);
void skia_rs_graphite_shaders_mangle_name(const uint8_t* base,
                                          size_t base_len,
                                          int32_t suffix,
                                          BytesCallback out_cb,
                                          void* ctx);
void skia_rs_graphite_shaders_mangle_uniform(const uint8_t* ssbo_idx,
                                             size_t ssbo_len,
                                             const uint8_t* name,
                                             size_t name_len,
                                             bool is_paint_color,
                                             int32_t suffix,
                                             BytesCallback out_cb,
                                             void* ctx);
void skia_rs_graphite_shaders_expression_varying_name(const uint8_t* name,
                                                      size_t name_len,
                                                      int32_t key_index,
                                                      BytesCallback out_cb,
                                                      void* ctx);
void skia_rs_graphite_shaders_emit_helper_decl(const uint8_t* name,
                                               size_t name_len,
                                               int32_t key_index,
                                               uint32_t required_flags,
                                               BytesCallback out_cb,
                                               void* ctx);
void skia_rs_graphite_shaders_format_local_matrix_expr(const uint8_t* upper,
                                                       size_t upper_len,
                                                       const uint8_t* trans,
                                                       size_t trans_len,
                                                       const uint8_t* frag_coord,
                                                       size_t frag_len,
                                                       BytesCallback out_cb,
                                                       void* ctx);

// ShaderInfo
void skia_rs_graphite_shaders_blend_info_for_mode(int32_t mode, RsBlendInfo* out);
void skia_rs_graphite_shaders_compute_depth_settings(uint8_t depth_stencil_format,
                                                     bool step_requires_depth,
                                                     bool step_performs_shading,
                                                     uint8_t* out_compare_op,
                                                     bool* out_write_enabled);
void skia_rs_graphite_shaders_resolve_final_blend(int32_t final_blend_snippet_id,
                                                  bool can_use_hw_blending,
                                                  uint8_t initial_dst_read,
                                                  int32_t* out_blend_mode,
                                                  uint8_t* out_dst_read);
void skia_rs_graphite_shaders_emit_intrinsic_constants(const RsBindingReqs* reqs,
                                                       BytesCallback out_cb,
                                                       void* ctx);
void skia_rs_graphite_shaders_emit_uniform_header(int32_t set,
                                                  int32_t buffer_id,
                                                  BytesCallback out_cb,
                                                  void* ctx);
void skia_rs_graphite_shaders_emit_step_storage_buffer(const RsBindingReqs* reqs,
                                                       const RsUniformDesc* uniforms,
                                                       size_t count,
                                                       BytesCallback out_cb,
                                                       void* ctx);
void skia_rs_graphite_shaders_emit_storage_fallback_texture(const RsBindingReqs* reqs,
                                                            const RsUniformDesc* uniforms,
                                                            size_t count,
                                                            BytesCallback out_cb,
                                                            void* ctx);
void skia_rs_graphite_shaders_emit_uniforms_from_ssbo(const uint8_t* idx_var,
                                                      size_t idx_len,
                                                      const RsUniformDesc* uniforms,
                                                      size_t count,
                                                      BytesCallback out_cb,
                                                      void* ctx);
void skia_rs_graphite_shaders_append_sampler_descs(const uint32_t* data,
                                                   size_t len,
                                                   SamplerDescCallback out_cb,
                                                   void* ctx);
void skia_rs_graphite_shaders_emit_color_output(uint8_t output_type,
                                                const uint8_t* out_color,
                                                size_t out_len,
                                                const uint8_t* in_color,
                                                size_t in_len,
                                                BytesCallback out_cb,
                                                void* ctx);
void skia_rs_graphite_shaders_format_labels(const uint8_t* step_name,
                                            size_t step_len,
                                            const uint8_t* paint_label,
                                            size_t paint_len,
                                            const uint8_t* rp_label,
                                            size_t rp_len,
                                            bool needs_local_coords,
                                            const uint8_t* swizzle,
                                            size_t swizzle_len,
                                            uint8_t dst_read,
                                            BytesCallback out_vs_cb,
                                            BytesCallback out_fs_cb,
                                            BytesCallback out_pipe_cb,
                                            void* ctx);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// ShaderCodeDictionary (`src/gpu/graphite/ShaderCodeDictionary.cpp`)
// ============================================================================

namespace {

static const char* add_text_to_arena(std::string_view text, SkArenaAlloc* arena) {
    char* textInArena = arena->makeArrayDefault<char>(text.size() + 1);
    SK_UNSAFE_TODO(memcpy(textInArena, text.data(), text.size()));
    SK_UNSAFE_TODO(textInArena[text.size()] = '\0');
    return textInArena;
}

std::string get_storage_buffer_access(const char* ssboIndex, const char* uniformName) {
    return SK_UNSAFE_TODO(
            SkSL::String::printf("combinedUniformData[%s].%s", ssboIndex, uniformName));
}

std::string get_mangled_name(const std::string& baseName, int manglingSuffix) {
    std::string out;
    skia_rs_graphite_shaders_mangle_name(
            reinterpret_cast<const uint8_t*>(baseName.data()),
            baseName.size(),
            manglingSuffix,
            &assign_std_string,
            &out);
    return out;
}

std::string get_mangled_uniform_name(const ShaderInfo& shaderInfo,
                                     const Uniform& uniform,
                                     int manglingSuffix) {
    const char* ssbo = shaderInfo.uniformSsboIndex();
    const char* uname = uniform.name();
    std::string out;
    skia_rs_graphite_shaders_mangle_uniform(
            reinterpret_cast<const uint8_t*>(ssbo),
            ssbo ? std::strlen(ssbo) : 0,
            reinterpret_cast<const uint8_t*>(uname),
            std::strlen(uname),
            uniform.isPaintColor(),
            manglingSuffix,
            &assign_std_string,
            &out);
    return out;
}

std::string get_mangled_sampler_name(const TextureAndSampler& tex, int manglingSuffix) {
    return get_mangled_name(tex.name(), manglingSuffix);
}

std::string get_mangled_struct_reference(const ShaderInfo& shaderInfo, const ShaderNode* node) {
    SkASSERT(node->entry()->fUniformStructName);
    std::string result = "node_" + std::to_string(node->keyIndex());
    if (shaderInfo.uniformSsboIndex()) {
        result = get_storage_buffer_access(shaderInfo.uniformSsboIndex(), result.c_str());
    }
    return result;
}

std::string stitch_csv(SkSpan<const std::string> args) {
    std::string code;
    const char* separator = "";
    for (const std::string& arg : args) {
        code += separator;
        code += arg;
        separator = ", ";
    }
    return code;
}

void append_defaults(TArray<std::string>* list,
                     const ShaderNode* node,
                     const ShaderSnippet::Args* args) {
    if (node->requiredFlags() & SnippetRequirementFlags::kPriorStageOutput) {
        list->push_back(args ? args->fPriorStageOutput.c_str() : "half4 inColor");
    }
    if (node->requiredFlags() & SnippetRequirementFlags::kBlenderDstColor) {
        list->push_back(args ? args->fBlenderDstColor.c_str() : "half4 destColor");
    }
    if (node->requiredFlags() & SnippetRequirementFlags::kLocalCoords) {
        list->push_back(args ? args->fFragCoord.c_str() : "float2 pos");
    }
    if (node->requiredFlags() & SnippetRequirementFlags::kPrimitiveColor) {
        list->push_back(args ? "primitiveColor" : "half4 primitiveColor");
    }
}

void append_uniforms(TArray<std::string>* list,
                     const ShaderInfo& shaderInfo,
                     const ShaderNode* node,
                     SkSpan<const std::string> childOutputs) {
    const ShaderSnippet* entry = node->entry();
    if (entry->fUniformStructName) {
        list->push_back(get_mangled_struct_reference(shaderInfo, node));
    } else {
        for (int i = 0; i < entry->fUniforms.size(); ++i) {
            list->push_back(get_mangled_uniform_name(
                    shaderInfo, entry->fUniforms[i], node->keyIndex()));
        }
    }
    for (int i = 0; i < entry->fTexturesAndSamplers.size(); ++i) {
        list->push_back(get_mangled_sampler_name(entry->fTexturesAndSamplers[i], node->keyIndex()));
    }
    if (node->requiredFlags() & SnippetRequirementFlags::kStorageBuffer) {
        list->push_back(ShaderInfo::kStorageBufferName);
    }
    if (!childOutputs.empty()) {
        list->push_back_n(childOutputs.size(), childOutputs.data());
    }
}

std::string invoke_node(const ShaderInfo& shaderInfo,
                        const ShaderNode* node,
                        const ShaderSnippet::Args& args) {
    std::string fnName;
    STArray<3, std::string> params;

    if (node->numChildren() == 0 && node->entry()->fStaticFunctionName) {
        fnName = node->entry()->fStaticFunctionName;
        append_defaults(&params, node, &args);
        append_uniforms(&params, shaderInfo, node, {});
    } else {
        fnName = get_mangled_name(node->entry()->fName, node->keyIndex());
        append_defaults(&params, node, &args);
    }
    return SkSL::String::printf("%s(%s)", fnName.c_str(), stitch_csv(params).c_str());
}

std::string emit_helper_declaration(const ShaderNode* node) {
    const char* name = node->entry()->fName;
    std::string out;
    skia_rs_graphite_shaders_emit_helper_decl(
            reinterpret_cast<const uint8_t*>(name),
            std::strlen(name),
            node->keyIndex(),
            static_cast<uint32_t>(node->requiredFlags().value()),
            &assign_std_string,
            &out);
    return out;
}

std::string GenerateSolidColorExpression(const ShaderInfo& shaderInfo,
                                         const ShaderNode* node,
                                         const ShaderSnippet::Args& /*args*/) {
    std::string uniform =
            get_mangled_uniform_name(shaderInfo, node->entry()->fUniforms[0], node->keyIndex());
    return SkSL::String::printf("half4(%s)", uniform.c_str());
}

std::string GenerateSolidColorPreamble(const ShaderInfo& shaderInfo, const ShaderNode* node) {
    std::string code = emit_helper_declaration(node) + " {return ";
    if (node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) {
        code += node->getExpressionVaryingName();
    } else if (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression) {
        code += "half4(0)";
    } else {
        code += GenerateSolidColorExpression(shaderInfo, node, ShaderSnippet::kDefaultArgs);
    }
    return code + ";}";
}

std::string GenerateLocalMatrixExpression(const ShaderInfo& shaderInfo,
                                          const ShaderNode* node,
                                          const ShaderSnippet::Args& args) {
    std::string upper2x2 =
            get_mangled_uniform_name(shaderInfo, node->entry()->fUniforms[0], node->keyIndex());
    std::string translation =
            get_mangled_uniform_name(shaderInfo, node->entry()->fUniforms[1], node->keyIndex());
    std::string out;
    skia_rs_graphite_shaders_format_local_matrix_expr(
            reinterpret_cast<const uint8_t*>(upper2x2.data()),
            upper2x2.size(),
            reinterpret_cast<const uint8_t*>(translation.data()),
            translation.size(),
            reinterpret_cast<const uint8_t*>(args.fFragCoord.data()),
            args.fFragCoord.size(),
            &assign_std_string,
            &out);
    return out;
}

std::string GenerateCoordNormalizeExpression(const ShaderInfo& shaderInfo,
                                             const ShaderNode* node,
                                             const ShaderSnippet::Args& args) {
    std::string uniform =
            get_mangled_uniform_name(shaderInfo, node->entry()->fUniforms[0], node->keyIndex());
    return SkSL::String::printf("(%s * %s)", uniform.c_str(), args.fFragCoord.c_str());
}

std::string GenerateCoordManipulationPreamble(const ShaderInfo& shaderInfo,
                                              const ShaderNode* node) {
    SkASSERT(node->numChildren() == 1);

    std::string perspectiveStatement;
    const ShaderSnippet::Args& defaultArgs = ShaderSnippet::kDefaultArgs;
    ShaderSnippet::Args localArgs = ShaderSnippet::kDefaultArgs;
    if (node->child(0)->requiredFlags() & SnippetRequirementFlags::kLocalCoords) {
        std::string controlUni =
                get_mangled_uniform_name(shaderInfo, node->entry()->fUniforms[0], node->keyIndex());

        if (node->codeSnippetId() == (int)BuiltInCodeSnippetID::kLocalMatrixShader) {
            if (node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) {
                localArgs.fFragCoord = node->getExpressionVaryingName();
            } else if (!(node->requiredFlags() & SnippetRequirementFlags::kOmitExpression)) {
                localArgs.fFragCoord = GenerateLocalMatrixExpression(shaderInfo, node, defaultArgs);
            }
        } else if (node->codeSnippetId() == (int)BuiltInCodeSnippetID::kLocalMatrixShaderPersp) {
            perspectiveStatement = SkSL::String::printf("float3 perspCoord = %s * %s.xy1;",
                                                        controlUni.c_str(),
                                                        defaultArgs.fFragCoord.c_str());
            localArgs.fFragCoord = "perspCoord.xy / perspCoord.z";
        } else if (node->codeSnippetId() == (int)BuiltInCodeSnippetID::kCoordNormalizeShader) {
            if (node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) {
                localArgs.fFragCoord = node->getExpressionVaryingName();
            } else if (!(node->requiredFlags() & SnippetRequirementFlags::kOmitExpression)) {
                localArgs.fFragCoord =
                        GenerateCoordNormalizeExpression(shaderInfo, node, defaultArgs);
            }
        } else {
            SkASSERT(node->codeSnippetId() == (int)BuiltInCodeSnippetID::kCoordClampShader);
            localArgs.fFragCoord = SkSL::String::printf("clamp(%s, %s.LT, %s.RB)",
                                                        defaultArgs.fFragCoord.c_str(),
                                                        controlUni.c_str(),
                                                        controlUni.c_str());
        }
    }

    std::string decl = emit_helper_declaration(node);
    std::string invokeChild = invoke_node(shaderInfo, node->child(0), localArgs);
    return SkSL::String::printf("%s { %s return %s; }",
                                decl.c_str(),
                                perspectiveStatement.c_str(),
                                invokeChild.c_str());
}

std::string GenerateComposePreamble(const ShaderInfo& shaderInfo, const ShaderNode* node) {
    SkASSERT(node->numChildren() >= 2);
    const ShaderNode* outer = node->child(node->numChildren() - 1);

    const ShaderSnippet::Args& defaultArgs = ShaderSnippet::kDefaultArgs;
    ShaderSnippet::Args outerArgs = ShaderSnippet::kDefaultArgs;
    int child = 0;
    if (outer->requiredFlags() & SnippetRequirementFlags::kLocalCoords) {
        outerArgs.fFragCoord = invoke_node(shaderInfo, node->child(child++), defaultArgs);
    }
    if (outer->requiredFlags() & SnippetRequirementFlags::kPriorStageOutput) {
        outerArgs.fPriorStageOutput = invoke_node(shaderInfo, node->child(child++), defaultArgs);
    }
    if (outer->requiredFlags() & SnippetRequirementFlags::kBlenderDstColor) {
        outerArgs.fBlenderDstColor = invoke_node(shaderInfo, node->child(child++), defaultArgs);
    }

    std::string decl = emit_helper_declaration(node);
    std::string invokeOuter = invoke_node(shaderInfo, outer, outerArgs);
    return SkSL::String::printf("%s { return %s; }", decl.c_str(), invokeOuter.c_str());
}

std::string NoopPreamble(const ShaderInfo&, const ShaderNode*) { return ""; }

class GraphitePipelineCallbacks : public SkSL::PipelineStage::Callbacks {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    GraphitePipelineCallbacks(const ShaderInfo& shaderInfo,
                              const ShaderNode* node,
                              std::string* preamble,
                              [[maybe_unused]] const SkRuntimeEffect* effect)
            : fShaderInfo(shaderInfo), fNode(node), fPreamble(preamble) {
        SkDEBUGCODE(fEffect = effect;)
    }

    std::string declareUniform(const SkSL::VarDeclaration* decl) override {
        std::string result = get_mangled_name(std::string(decl->var()->name()), fNode->keyIndex());
        if (fShaderInfo.uniformSsboIndex()) {
            result = get_storage_buffer_access(fShaderInfo.uniformSsboIndex(), result.c_str());
        }
        return result;
    }

    void defineFunction(const char* decl, const char* body, bool isMain) override {
        if (isMain) {
            SkSL::String::appendf(fPreamble, "%s { %s }",
                                  emit_helper_declaration(fNode).c_str(), body);
        } else {
            SkSL::String::appendf(fPreamble, "%s {%s}\n", decl, body);
        }
    }
    void declareFunction(const char* decl) override { *fPreamble += std::string(decl); }
    void defineStruct(const char* def) override { *fPreamble += std::string(def); }
    void declareGlobal(const char* decl) override { *fPreamble += std::string(decl); }

    std::string sampleShader(int index, std::string coords) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fFragCoord = coords;
        return invoke_node(fShaderInfo, fNode->child(index), args);
    }
    std::string sampleColorFilter(int index, std::string color) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = color;
        return invoke_node(fShaderInfo, fNode->child(index), args);
    }
    std::string sampleBlender(int index, std::string src, std::string dst) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = src;
        args.fBlenderDstColor = dst;
        return invoke_node(fShaderInfo, fNode->child(index), args);
    }
    std::string toLinearSrgb(std::string color) override {
        const ShaderNode* toLinearSrgbNode = fNode->child(fNode->numChildren() - 2);
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = SkSL::String::printf("(%s).rgb1", color.c_str());
        std::string xformedColor = invoke_node(fShaderInfo, toLinearSrgbNode, args);
        return SkSL::String::printf("(%s).rgb", xformedColor.c_str());
    }
    std::string fromLinearSrgb(std::string color) override {
        const ShaderNode* fromLinearSrgbNode = fNode->child(fNode->numChildren() - 1);
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = SkSL::String::printf("(%s).rgb1", color.c_str());
        std::string xformedColor = invoke_node(fShaderInfo, fromLinearSrgbNode, args);
        return SkSL::String::printf("(%s).rgb", xformedColor.c_str());
    }
    std::string getMangledName(const char* name) override {
        return get_mangled_name(name, fNode->keyIndex());
    }

private:
    const ShaderInfo& fShaderInfo;
    const ShaderNode* fNode;
    std::string* fPreamble;
    SkDEBUGCODE(const SkRuntimeEffect* fEffect;)
};

class MeshProgramCallbacks : public SkSL::PipelineStage::Callbacks {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    MeshProgramCallbacks(std::string mainFn,
                         const ShaderInfo* shaderInfo,
                         const ShaderNode* node)
            : fMainFn(mainFn), fShaderInfo(shaderInfo), fNode(node) {}

    std::string getMainName() override { return fMainFn; }
    void defineFunction(const char* declaration, const char* body, bool /*isMain*/) override {
        fPreamble = fPreamble.append(
                SK_UNSAFE_TODO(SkSL::String::printf("%s {\n %s }\n", declaration, body)));
    }
    void declareFunction(const char*) override {}
    void defineStruct(const char* definition) override {
        fPreamble = fPreamble.append(definition).append("\n");
    }
    void declareGlobal(const char* declaration) override {
        fPreamble = fPreamble.append(declaration).append("\n");
    }
    std::string declareUniform(const SkSL::VarDeclaration* decl) override {
        const std::string uniformName = std::string(decl->var()->name());
        if (fShaderInfo && fShaderInfo->uniformSsboIndex()) {
            return SK_UNSAFE_TODO(SkSL::String::printf("combinedUniformData[%s].%s",
                                                       fShaderInfo->uniformSsboIndex(),
                                                       uniformName.c_str()));
        }
        return uniformName;
    }
    std::string sampleShader(int index, std::string coords) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fFragCoord = coords;
        return invoke_node(*fShaderInfo, fNode->child(index), args);
    }
    std::string sampleColorFilter(int index, std::string color) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = color;
        return invoke_node(*fShaderInfo, fNode->child(index), args);
    }
    std::string sampleBlender(int index, std::string src, std::string dst) override {
        ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
        args.fPriorStageOutput = src;
        args.fBlenderDstColor = dst;
        return invoke_node(*fShaderInfo, fNode->child(index), args);
    }
    std::string toLinearSrgb(std::string) override {
        SK_ABORT("Color transform intrinsics not allowed.");
    }
    std::string fromLinearSrgb(std::string) override {
        SK_ABORT("Color transform intrinsics not allowed.");
    }

    std::string fPreamble;
    std::string fMainFn;
    const ShaderInfo* fShaderInfo;
    const ShaderNode* fNode;
};

std::string GenerateRuntimeShaderPreamble(const ShaderInfo& shaderInfo, const ShaderNode* node) {
    SkASSERT(node->codeSnippetId() >= kBuiltInCodeSnippetIDCount);
    const SkRuntimeEffect* effect;
    if (IsSkiaKnownRuntimeEffect(node->codeSnippetId())) {
        effect = GetKnownRuntimeEffect(static_cast<StableKey>(node->codeSnippetId()));
    } else if (IsViableUserDefinedKnownRuntimeEffect(node->codeSnippetId())) {
        effect = shaderInfo.shaderCodeDictionary()->getUserDefinedKnownRuntimeEffect(
                node->codeSnippetId());
    } else {
        SkASSERT(IsUserDefinedRuntimeEffect(node->codeSnippetId()));
        effect = shaderInfo.runtimeEffectDictionary()->find(node->codeSnippetId());
    }
    SkASSERT(effect);

    const SkSL::Program& program = SkRuntimeEffectPriv::Program(*effect);
    const ShaderSnippet::Args& args = ShaderSnippet::kDefaultArgs;
    std::string preamble;
    GraphitePipelineCallbacks callbacks{shaderInfo, node, &preamble, effect};
    SkSL::PipelineStage::ConvertProgram(program,
                                        args.fFragCoord.c_str(),
                                        args.fPriorStageOutput.c_str(),
                                        args.fBlenderDstColor.c_str(),
                                        &callbacks);
    return preamble;
}

static bool all_sample_usages_are_passthrough(const SkRuntimeEffect* effect) {
    for (size_t i = 0; i < effect->children().size(); ++i) {
        if (!SkRuntimeEffectPriv::ChildSampleUsage(effect, i).isPassThrough()) {
            return false;
        }
    }
    return true;
}

}  // anonymous namespace

const ShaderSnippet::Args ShaderSnippet::kDefaultArgs = {"inColor", "destColor", "pos"};

std::string ShaderNode::generateDefaultPreamble(const ShaderInfo& shaderInfo) const {
    if (this->numChildren() == 0) {
        return "";
    }
    std::string code = emit_helper_declaration(this) + " {";
    STArray<2, std::string> childOutputVarNames;
    for (const ShaderNode* child : this->children()) {
        childOutputVarNames.push_back(
                child->invokeAndAssign(shaderInfo, ShaderSnippet::kDefaultArgs, &code));
    }
    STArray<3, std::string> params;
    append_defaults(&params, this, &ShaderSnippet::kDefaultArgs);
    append_uniforms(&params, shaderInfo, this, childOutputVarNames);
    SkSL::String::appendf(&code, "return %s(%s);}",
                          this->entry()->fStaticFunctionName, stitch_csv(params).c_str());
    return code;
}

std::string ShaderNode::invokeAndAssign(const ShaderInfo& shaderInfo,
                                        const ShaderSnippet::Args& args,
                                        std::string* funcBody) const {
    std::string expr = invoke_node(shaderInfo, this, args);
    std::string outputVar = get_mangled_name("outColor", this->keyIndex());
#if defined(SK_DEBUG)
    SkSL::String::appendf(funcBody, "// [%d] %s\nhalf4 %s = %s;",
                          this->keyIndex(), this->entry()->fName,
                          outputVar.c_str(), expr.c_str());
#else
    SkSL::String::appendf(funcBody, "half4 %s = %s;", outputVar.c_str(), expr.c_str());
#endif
    return outputVar;
}

std::string ShaderNode::getExpressionVaryingName() const {
    const char* name = this->entry()->fName;
    std::string out;
    skia_rs_graphite_shaders_expression_varying_name(
            reinterpret_cast<const uint8_t*>(name),
            std::strlen(name),
            this->keyIndex(),
            &assign_std_string,
            &out);
    return out;
}

UniquePaintParamsID ShaderCodeDictionary::findOrCreate(PaintParamsKeyBuilder* builder) {
    AutoLockBuilderAsKey keyView{builder};
    return this->findOrCreate(*keyView);
}

UniquePaintParamsID ShaderCodeDictionary::findOrCreate(const PaintParamsKey& ppk) {
    if (!ppk.isValid()) {
        return UniquePaintParamsID::Invalid();
    }
    SkAutoSpinlock lock{fSpinLock};
    UniquePaintParamsID* existingEntry = fPaintKeyToID.find(ppk);
    if (existingEntry) {
        SkASSERT(fIDToPaintKey[(*existingEntry).asUInt()] == ppk);
        return *existingEntry;
    }
    PaintParamsKey key = ppk.clone(&fArena);
    UniquePaintParamsID newID{SkTo<uint32_t>(fIDToPaintKey.size())};
    fPaintKeyToID.set(key, newID);
    fIDToPaintKey.push_back(key);
    return newID;
}

PaintParamsKey ShaderCodeDictionary::lookup(UniquePaintParamsID codeID) const {
    if (!codeID.isValid()) {
        return PaintParamsKey::Invalid();
    }
    SkAutoSpinlock lock{fSpinLock};
    SkASSERT(codeID.asUInt() < SkTo<uint32_t>(fIDToPaintKey.size()));
    return fIDToPaintKey[codeID.asUInt()];
}

const ShaderSnippet* ShaderCodeDictionary::getEntry(int codeSnippetID) const {
    if (codeSnippetID < 0) {
        return nullptr;
    }
    if (codeSnippetID < kBuiltInCodeSnippetIDCount) {
        return &fBuiltInCodeSnippets[codeSnippetID];
    }
    SkAutoSpinlock lock{fSpinLock};
    if (IsSkiaKnownRuntimeEffect(codeSnippetID)) {
        int knownRTECodeSnippetID = codeSnippetID - kSkiaKnownRuntimeEffectsStart;
        SkASSERT(fKnownRuntimeEffectCodeSnippets[knownRTECodeSnippetID].fPreambleGenerator);
        return &fKnownRuntimeEffectCodeSnippets[knownRTECodeSnippetID];
    }
    if (IsViableUserDefinedKnownRuntimeEffect(codeSnippetID)) {
        int index = codeSnippetID - kUserDefinedKnownRuntimeEffectsStart;
        if (index >= fUserDefinedKnownCodeSnippets.size()) {
            return nullptr;
        }
        SkASSERT(fUserDefinedKnownCodeSnippets[index].fPreambleGenerator);
        return &fUserDefinedKnownCodeSnippets[index];
    }
    if (IsUserDefinedRuntimeEffect(codeSnippetID)) {
        int userDefinedCodeSnippetID = codeSnippetID - kUnknownRuntimeEffectIDStart;
        if (userDefinedCodeSnippetID < SkTo<int>(fUserDefinedCodeSnippets.size())) {
            return &fUserDefinedCodeSnippets[userDefinedCodeSnippetID];
        }
    }
    return nullptr;
}

const SkRuntimeEffect* ShaderCodeDictionary::getUserDefinedKnownRuntimeEffect(
        int codeSnippetID) const {
    if (codeSnippetID < 0) {
        return nullptr;
    }
    if (IsViableUserDefinedKnownRuntimeEffect(codeSnippetID)) {
        int index = codeSnippetID - kUserDefinedKnownRuntimeEffectsStart;
        if (index >= fUserDefinedKnownRuntimeEffects.size()) {
            return nullptr;
        }
        SkASSERT(fUserDefinedKnownRuntimeEffects[index]);
        return fUserDefinedKnownRuntimeEffects[index].get();
    }
    return nullptr;
}

std::string ShaderCodeDictionary::GenerateMeshVSPreamble(const ShaderInfo& shaderInfo,
                                                         const ShaderNode* node) {
    const SkMeshSpecification* spec =
            shaderInfo.runtimeEffectDictionary()->findMeshSpec(node->codeSnippetId());
    SkASSERT(spec);
    const SkSL::Program* vsProgram = SkMeshSpecificationPriv::VS(*spec);
    MeshProgramCallbacks vsCallbacks(MeshRenderStep::kMeshVSMainName, &shaderInfo, node);
    SkSL::PipelineStage::ConvertProgram(*vsProgram, nullptr, nullptr, nullptr, &vsCallbacks);
    return vsCallbacks.fPreamble;
}

std::string ShaderCodeDictionary::GenerateMeshFSPreamble(const ShaderInfo& shaderInfo,
                                                         const ShaderNode* node) {
    const SkMeshSpecification* spec =
            shaderInfo.runtimeEffectDictionary()->findMeshSpec(node->codeSnippetId());
    SkASSERT(spec);
    const SkSL::Program* fsProgram = SkMeshSpecificationPriv::FS(*spec);
    MeshProgramCallbacks fsCallbacks(MeshRenderStep::kMeshFSMainName, &shaderInfo, node);
    SkSL::PipelineStage::ConvertProgram(*fsProgram, nullptr, nullptr, nullptr, &fsCallbacks);
    return fsCallbacks.fPreamble;
}

#if defined(SK_DEBUG)
bool ShaderCodeDictionary::isValidID(int snippetID) const {
    if (snippetID < 0) {
        return false;
    }
    if (snippetID < kBuiltInCodeSnippetIDCount) {
        return true;
    }
    if (IsSkiaKnownRuntimeEffect(snippetID)) {
        return true;
    }
    if (this->isUserDefinedKnownRuntimeEffect(snippetID)) {
        return true;
    }
    SkAutoSpinlock lock{fSpinLock};
    if (IsUserDefinedRuntimeEffect(snippetID)) {
        int userDefinedCodeSnippetID = snippetID - kUnknownRuntimeEffectIDStart;
        return userDefinedCodeSnippetID < SkTo<int>(fUserDefinedCodeSnippets.size());
    }
    return false;
}

void ShaderCodeDictionary::dump(const Caps* caps, UniquePaintParamsID id) const {
    this->lookup(id).dump(caps, this, id);
}
#endif

SkSLType ShaderCodeDictionary::UniformTypeToSkSLType(const SkRuntimeEffect::Uniform& u) {
    return static_cast<SkSLType>(skia_rs_graphite_shaders_uniform_type_to_sksl_type(
            static_cast<int32_t>(u.type), static_cast<uint32_t>(u.flags)));
}

SkSpan<const Uniform> ShaderCodeDictionary::convertUniforms(const SkRuntimeEffect* effect) {
    return ShaderCodeDictionary::ConvertRuntimeEffectUniforms(effect->uniforms(), &fArena);
}

SkSpan<const Uniform> ShaderCodeDictionary::ConvertRuntimeEffectUniforms(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms,
        SkArenaAlloc* arena) {
    using rteUniform = SkRuntimeEffect::Uniform;
    const int numUniforms = uniforms.size();
    Uniform* uniformArray = arena->makeInitializedArray<Uniform>(numUniforms, [&](int index) {
        const rteUniform* u = &uniforms[index];
        const char* name = add_text_to_arena(u->name, arena);
        SkSLType type = ShaderCodeDictionary::UniformTypeToSkSLType(*u);
        return (u->flags & rteUniform::kArray_Flag) ? Uniform(name, type, u->count)
                                                    : Uniform(name, type);
    });
    return SkSpan<const Uniform>(uniformArray, numUniforms);
}

ShaderSnippet ShaderCodeDictionary::convertRuntimeEffect(const SkRuntimeEffect* effect,
                                                         const char* name) {
    uint32_t rawFlags = skia_rs_graphite_shaders_rte_requirement_flags(
            effect->allowShader(),
            effect->allowColorFilter(),
            effect->allowBlender(),
            effect->allowShader() ? all_sample_usages_are_passthrough(effect) : false);
    SkEnumBitMask<SnippetRequirementFlags> snippetFlags =
            static_cast<SnippetRequirementFlags>(rawFlags);

    int numChildrenIncColorTransforms =
            SkTo<int>(effect->children().size()) +
            (SkRuntimeEffectPriv::UsesColorTransform(effect) ? 2 : 0);

    return ShaderSnippet(name,
                         nullptr,
                         snippetFlags,
                         this->convertUniforms(effect),
                         {},
                         GenerateRuntimeShaderPreamble,
                         numChildrenIncColorTransforms);
}

int ShaderCodeDictionary::findOrCreateRuntimeEffectSnippet(const SkRuntimeEffect* effect) {
    SkAutoSpinlock lock{fSpinLock};

    if (int stableKey = SkRuntimeEffectPriv::StableKey(*effect)) {
        if (IsSkiaKnownRuntimeEffect(stableKey)) {
            int index = stableKey - kSkiaKnownRuntimeEffectsStart;
            if (!fKnownRuntimeEffectCodeSnippets[index].fPreambleGenerator) {
                const uint8_t* namePtr = nullptr;
                size_t nameLen = 0;
                const char* name = "$Unknown";
                if (skia_rs_graphite_shaders_known_rte_name(stableKey, &namePtr, &nameLen)) {
                    name = add_text_to_arena(
                            std::string_view(reinterpret_cast<const char*>(namePtr), nameLen),
                            &fArena);
                }
                fKnownRuntimeEffectCodeSnippets[index] = this->convertRuntimeEffect(effect, name);
            }
            return stableKey;
        } else if (IsViableUserDefinedKnownRuntimeEffect(stableKey)) {
            int index = stableKey - kUserDefinedKnownRuntimeEffectsStart;
            if (index >= fUserDefinedKnownCodeSnippets.size()) {
                return -1;
            }
            return stableKey;
        }
        return -1;
    }

    RuntimeEffectKey key;
    key.fHash = SkRuntimeEffectPriv::Hash(*effect);
    key.fUniformSize = effect->uniformSize();

    int32_t* existingCodeSnippetID = fRuntimeEffectMap.find(key);
    if (existingCodeSnippetID) {
        return *existingCodeSnippetID;
    }

    static const char* kDefaultName = "RuntimeEffect";
    fUserDefinedCodeSnippets.push_back(this->convertRuntimeEffect(
            effect,
            SkRuntimeEffectPriv::HasName(*effect) ? SkRuntimeEffectPriv::GetName(*effect)
                                                  : kDefaultName));
    int newCodeSnippetID = kUnknownRuntimeEffectIDStart + fUserDefinedCodeSnippets.size() - 1;
    fRuntimeEffectMap.set(key, newCodeSnippetID);
    return newCodeSnippetID;
}

int ShaderCodeDictionary::findOrCreateMeshSnippet(const SkMeshSpecification* spec) {
    SkAutoSpinlock lock{fSpinLock};

    MeshSpecKey key;
    key.fHash = SkMeshSpecificationPriv::Hash(*spec);
    key.fAttributeStride = static_cast<uint32_t>(spec->stride());
    key.fUniformSize = static_cast<uint32_t>(spec->uniformSize());

    int32_t* existingCodeSnippetID = fMeshMap.find(key);
    if (existingCodeSnippetID) {
        return *existingCodeSnippetID;
    }

    ShaderSnippet snippet = this->convertMeshShader(spec);
    fUserDefinedCodeSnippets.push_back(std::move(snippet));
    int newCodeSnippetID = kUnknownRuntimeEffectIDStart + fUserDefinedCodeSnippets.size() - 1;
    fMeshMap.set(key, newCodeSnippetID);
    return newCodeSnippetID;
}

ShaderSnippet ShaderCodeDictionary::convertMeshShader(const SkMeshSpecification* spec) {
    int numChildren = SkTo<int>(spec->children().size());
    return ShaderSnippet("MeshShader",
                         nullptr,
                         SnippetRequirementFlags::kNone,
                         {},
                         {},
                         NoopPreamble,
                         numChildren);
}

void ShaderCodeDictionary::registerUserDefinedKnownRuntimeEffects(
        SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects) {
    SkAutoSpinlock lock{fSpinLock};

    for (const sk_sp<SkRuntimeEffect>& u : userDefinedKnownRuntimeEffects) {
        if (!u) {
            continue;
        }
        if (fUserDefinedKnownCodeSnippets.size() >= kUserDefinedKnownRuntimeEffectsReservedCnt) {
            SKIA_LOG_W("Too many user-defined known runtime effects. Only %d out of %zu "
                       "will be known.\n",
                       kUserDefinedKnownRuntimeEffectsReservedCnt,
                       userDefinedKnownRuntimeEffects.size());
            return;
        }

        RuntimeEffectKey key;
        key.fHash = SkRuntimeEffectPriv::Hash(*u);
        key.fUniformSize = u->uniformSize();

        if (fRuntimeEffectMap.find(key)) {
            continue;
        }

        static const char* kDefaultName = "UserDefinedKnownRuntimeEffect";
        fUserDefinedKnownCodeSnippets.push_back(this->convertRuntimeEffect(
                u.get(),
                SkRuntimeEffectPriv::HasName(*u) ? SkRuntimeEffectPriv::GetName(*u)
                                                 : kDefaultName));
        int stableID =
                kUserDefinedKnownRuntimeEffectsStart + fUserDefinedKnownCodeSnippets.size() - 1;
        SkRuntimeEffectPriv::SetStableKey(u.get(), stableID);
        fUserDefinedKnownRuntimeEffects.push_back(u);
        fRuntimeEffectMap.set(key, stableID);
    }

    SkASSERT(fUserDefinedKnownCodeSnippets.size() == fUserDefinedKnownRuntimeEffects.size());
}

bool ShaderCodeDictionary::isUserDefinedKnownRuntimeEffect(int candidate) const {
    if (!IsViableUserDefinedKnownRuntimeEffect(candidate)) {
        return false;
    }
    int index = candidate - kUserDefinedKnownRuntimeEffectsStart;
    return index < fUserDefinedKnownCodeSnippets.size();
}

#if defined(GPU_TEST_UTILS)
int ShaderCodeDictionary::numUserDefinedRuntimeEffects() const {
    SkAutoSpinlock lock{fSpinLock};
    return fUserDefinedCodeSnippets.size();
}

int ShaderCodeDictionary::numUserDefinedKnownRuntimeEffects() const {
    return fUserDefinedKnownCodeSnippets.size();
}
#endif

ShaderCodeDictionary::ShaderCodeDictionary(
        Layout layout,
        SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : fLayout(layout) {
    fIDToPaintKey.push_back(PaintParamsKey::Invalid());

#if defined(SK_LEGACY_LINEAR_INSET)
    constexpr bool kLegacyInset = true;
#else
    constexpr bool kLegacyInset = false;
#endif

    const size_t count = skia_rs_graphite_shaders_builtin_count();
    SkASSERT(count == kBuiltInCodeSnippetIDCount);

    for (size_t i = 0; i < count; ++i) {
        RsBuiltinSnippetInfo info{};
        SkAssertResult(skia_rs_graphite_shaders_builtin_info(i, kLegacyInset, &info));

        const char* name = add_text_to_arena(
                std::string_view(reinterpret_cast<const char*>(info.name), info.name_len),
                &fArena);
        const char* staticFn =
                (info.static_fn && info.static_fn_len > 0)
                        ? add_text_to_arena(
                                  std::string_view(reinterpret_cast<const char*>(info.static_fn),
                                                   info.static_fn_len),
                                  &fArena)
                        : nullptr;

        TArray<Uniform> uniforms;
        uniforms.reserve_exact(info.num_uniforms);
        for (size_t uIdx = 0; uIdx < info.num_uniforms; ++uIdx) {
            RsUniformDesc ud{};
            SkAssertResult(skia_rs_graphite_shaders_builtin_uniform(i, uIdx, &ud));
            if (ud.is_paint_color) {
                uniforms.push_back(Uniform::PaintColor());
            } else {
                const char* uName = add_text_to_arena(
                        std::string_view(reinterpret_cast<const char*>(ud.name), ud.name_len),
                        &fArena);
                SkSLType ty = static_cast<SkSLType>(ud.sksl_type);
                if (ud.count > 0) {
                    uniforms.push_back(Uniform(uName, ty, ud.count));
                } else {
                    uniforms.push_back(Uniform(uName, ty));
                }
            }
        }

        TArray<TextureAndSampler> samplers;
        samplers.reserve_exact(info.num_samplers);
        for (size_t sIdx = 0; sIdx < info.num_samplers; ++sIdx) {
            const uint8_t* sPtr = nullptr;
            size_t sLen = 0;
            SkAssertResult(skia_rs_graphite_shaders_builtin_sampler(i, sIdx, &sPtr, &sLen));
            const char* sName = add_text_to_arena(
                    std::string_view(reinterpret_cast<const char*>(sPtr), sLen), &fArena);
            samplers.push_back(TextureAndSampler(sName));
        }

        ShaderSnippet::GeneratePreambleForSnippetFn preambleFn = nullptr;
        switch (info.preamble_kind) {
            case 1: preambleFn = GenerateSolidColorPreamble; break;
            case 2: preambleFn = GenerateCoordManipulationPreamble; break;
            case 3: preambleFn = GenerateComposePreamble; break;
            case 4: preambleFn = GenerateRuntimeShaderPreamble; break;
            case 5: preambleFn = NoopPreamble; break;
            default: preambleFn = nullptr; break;
        }

        ShaderSnippet::GenerateLiftableExpressionFn liftFn = nullptr;
        switch (info.liftable_expr_kind) {
            case 1: liftFn = GenerateSolidColorExpression; break;
            case 2: liftFn = GenerateLocalMatrixExpression; break;
            case 3: liftFn = GenerateCoordNormalizeExpression; break;
            default: liftFn = nullptr; break;
        }

        fBuiltInCodeSnippets[i] = ShaderSnippet(
                name,
                staticFn,
                static_cast<SnippetRequirementFlags>(info.requirement_flags),
                SkSpan<const Uniform>(uniforms),
                SkSpan<const TextureAndSampler>(samplers),
                preambleFn,
                info.num_children,
                liftFn,
                static_cast<ShaderSnippet::LiftableExpressionType>(info.liftable_expr_type),
                static_cast<Interpolation>(info.liftable_expr_interpolation));
    }

    for (int i = 0; i < kBuiltInCodeSnippetIDCount; ++i) {
        ShaderSnippet& snippet = fBuiltInCodeSnippets[i];
        SkASSERT(snippet.fName);
        if (snippet.fUniformStructName) {
            auto offsetCalculator = UniformOffsetCalculator::ForStruct(fLayout);
            for (int j = 0; j < snippet.fUniforms.size(); ++j) {
                SkASSERT(!snippet.fUniforms[j].isPaintColor());
                offsetCalculator.advanceOffset(snippet.fUniforms[j].type(),
                                               snippet.fUniforms[j].count());
            }
            snippet.fRequiredAlignment = offsetCalculator.requiredAlignment();
        }
    }

    this->registerUserDefinedKnownRuntimeEffects(userDefinedKnownRuntimeEffects);
}

// ============================================================================
// ShaderInfo (`src/gpu/graphite/ShaderInfo.cpp`)
// ============================================================================

namespace {

struct LiftedExpression {
    raw_ptr<const ShaderNode> fNode;
    ShaderSnippet::Args fArgs;
    bool fEmitVarying = true;
};

static inline skgpu::BlendInfo from_rs_blend_info(const RsBlendInfo& b) {
    return {
        static_cast<skgpu::BlendEquation>(b.equation),
        static_cast<skgpu::BlendCoeff>(b.src_coeff),
        static_cast<skgpu::BlendCoeff>(b.dst_coeff),
        SK_PMColor4fTRANSPARENT,
        b.writes_color,
    };
}

static inline skgpu::BlendInfo lookup_blend_info(SkBlendMode mode) {
    RsBlendInfo b{};
    skia_rs_graphite_shaders_blend_info_for_mode(static_cast<int32_t>(mode), &b);
    return from_rs_blend_info(b);
}

static inline void pack_uniforms(SkSpan<const Uniform> uniforms, std::vector<RsUniformDesc>& out) {
    out.clear();
    out.reserve(uniforms.size());
    for (const Uniform& u : uniforms) {
        const char* name = u.name();
        out.push_back({
            reinterpret_cast<const uint8_t*>(name),
            std::strlen(name),
            static_cast<int8_t>(u.type()),
            static_cast<int32_t>(u.count()),
            u.isPaintColor(),
        });
    }
}

std::string get_uniform_header(int set, int bufferID) {
    std::string result;
    skia_rs_graphite_shaders_emit_uniform_header(set, bufferID, &assign_std_string, &result);
    return result;
}

std::string get_uniforms(UniformOffsetCalculator* offsetter,
                         SkSpan<const Uniform> uniforms,
                         int manglingSuffix,
                         bool* wrotePaintColor) {
    std::string result;
    std::string uniformName;
    for (const Uniform& u : uniforms) {
        uniformName = u.name();
        if (u.isPaintColor() && wrotePaintColor) {
            if (*wrotePaintColor) {
#if defined(SK_DEBUG)
                SkSL::String::appendf(&result, "// deduplicated %s\n", u.name());
#endif
                continue;
            }
            *wrotePaintColor = true;
        } else if (manglingSuffix >= 0) {
            uniformName.append("_");
            uniformName.append(std::to_string(manglingSuffix));
        }

        SkSL::String::appendf(&result,
                              "layout(offset=%d) %s %s",
                              offsetter->advanceOffset(u.type(), u.count()),
                              SkSLTypeString(u.type()),
                              uniformName.c_str());
        if (u.count()) {
            result.append("[");
            result.append(std::to_string(u.count()));
            result.append("]");
        }
        result.append(";\n");
    }
    return result;
}

std::string get_node_uniforms(UniformOffsetCalculator* offsetter,
                              const ShaderNode* node,
                              int* numUniforms,
                              int* numUnliftedUniforms,
                              bool* wrotePaintColor) {
    std::string result;
    SkSpan<const Uniform> uniforms = node->entry()->fUniforms;

    if (!uniforms.empty()) {
        *numUniforms += uniforms.size();
        if (!((node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) ||
              (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression))) {
            *numUnliftedUniforms += uniforms.size();
        }
        if (node->entry()->fUniformStructName) {
            auto substruct = UniformOffsetCalculator::ForStruct(offsetter->layout());
            for (const Uniform& u : uniforms) {
                substruct.advanceOffset(u.type(), u.count());
            }
            const int structOffset = offsetter->advanceStruct(substruct);
            SkSL::String::appendf(&result, "layout(offset=%d) %s node_%d;",
                                  structOffset, node->entry()->fUniformStructName,
                                  node->keyIndex());
        } else {
#if defined(SK_DEBUG)
            SkSL::String::appendf(&result, "// %d - %s uniforms\n",
                                  node->keyIndex(), node->entry()->fName);
#endif
            result += get_uniforms(offsetter, uniforms, node->keyIndex(), wrotePaintColor);
        }
    }
    for (const ShaderNode* child : node->children()) {
        result += get_node_uniforms(
                offsetter, child, numUniforms, numUnliftedUniforms, wrotePaintColor);
    }
    return result;
}

std::string get_ssbo_fields(SkSpan<const Uniform> uniforms,
                            int manglingSuffix,
                            bool* wrotePaintColor) {
    std::string result;
    std::string uniformName;
    for (const Uniform& u : uniforms) {
        uniformName = u.name();
        if (u.isPaintColor() && wrotePaintColor) {
            if (*wrotePaintColor) {
#if defined(SK_DEBUG)
                SkSL::String::appendf(&result, "// deduplicated %s\n", u.name());
#endif
                continue;
            }
            *wrotePaintColor = true;
        } else if (manglingSuffix >= 0) {
            uniformName.append("_");
            uniformName.append(std::to_string(manglingSuffix));
        }

        SkSL::String::appendf(&result, "%s %s", SkSLTypeString(u.type()), uniformName.c_str());
        if (u.count()) {
            SkSL::String::appendf(&result, "[%d]", u.count());
        }
        result.append(";\n");
    }
    return result;
}

std::string get_node_ssbo_fields(const ShaderNode* node,
                                 int* numUniforms,
                                 int* numUnliftedUniforms,
                                 bool* wrotePaintColor) {
    std::string result;
    SkSpan<const Uniform> uniforms = node->entry()->fUniforms;
    if (!uniforms.empty()) {
        *numUniforms += uniforms.size();
        if (!((node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) ||
              (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression))) {
            *numUnliftedUniforms += uniforms.size();
        }
        if (node->entry()->fUniformStructName) {
            SkSL::String::appendf(&result, "%s node_%d;",
                                  node->entry()->fUniformStructName, node->keyIndex());
        } else {
#if defined(SK_DEBUG)
            SkSL::String::appendf(&result, "// %d - %s uniforms\n",
                                  node->keyIndex(), node->entry()->fName);
#endif
            result += get_ssbo_fields(uniforms, node->keyIndex(), wrotePaintColor);
        }
    }
    for (const ShaderNode* child : node->children()) {
        result += get_node_ssbo_fields(child, numUniforms, numUnliftedUniforms, wrotePaintColor);
    }
    return result;
}

std::string emit_intrinsic_constants(const ResourceBindingRequirements& bindingReqs) {
    RsBindingReqs reqs = to_rs_binding_reqs(bindingReqs);
    std::string out;
    skia_rs_graphite_shaders_emit_intrinsic_constants(&reqs, &assign_std_string, &out);
    return out;
}

std::string emit_combined_uniforms(int set,
                                   int bufferID,
                                   const Layout layout,
                                   SkSpan<const ShaderNode*> nodes,
                                   SkSpan<const Uniform> stepUniforms,
                                   int* numPaintUniforms,
                                   int* numUnliftedPaintUniforms,
                                   bool* wrotePaintColor) {
    auto offsetter = UniformOffsetCalculator::ForTopLevel(layout);
    std::string result = get_uniform_header(set, bufferID);
    for (const ShaderNode* n : nodes) {
        result += get_node_uniforms(
                &offsetter, n, numPaintUniforms, numUnliftedPaintUniforms, wrotePaintColor);
    }
    if (!stepUniforms.empty()) {
        result += get_uniforms(&offsetter, stepUniforms, -1, nullptr);
    }
    result.append("};\n\n");
    if (*numPaintUniforms == 0 && stepUniforms.empty()) {
        return {};
    }
    return result;
}

std::string emit_combined_storage_buffer(int set,
                                         int bufferID,
                                         SkSpan<const ShaderNode*> nodes,
                                         SkSpan<const Uniform> stepUniforms,
                                         int* numPaintUniforms,
                                         int* numUnliftedPaintUniforms,
                                         bool* wrotePaintColor) {
    std::string fields;
    for (const ShaderNode* n : nodes) {
        fields += get_node_ssbo_fields(
                n, numPaintUniforms, numUnliftedPaintUniforms, wrotePaintColor);
    }
    if (!stepUniforms.empty()) {
        fields += get_ssbo_fields(stepUniforms, -1, nullptr);
    }
    if (*numPaintUniforms == 0 && stepUniforms.empty()) {
        return {};
    }
    return SkSL::String::printf(
            "struct CombinedUniformData {%s};\n"
            "layout (set=%d, binding=%d) readonly buffer CombinedUniforms {"
            "CombinedUniformData combinedUniformData[];};\n",
            fields.c_str(), set, bufferID);
}

std::string emit_uniforms_from_storage_buffer(const char* indexVariableName,
                                              SkSpan<const Uniform> uniforms) {
    std::vector<RsUniformDesc> packed;
    pack_uniforms(uniforms, packed);
    std::string out;
    skia_rs_graphite_shaders_emit_uniforms_from_ssbo(
            reinterpret_cast<const uint8_t*>(indexVariableName),
            std::strlen(indexVariableName),
            packed.data(),
            packed.size(),
            &assign_std_string,
            &out);
    return out;
}

std::string emit_step_storage_buffer(const ResourceBindingRequirements& bindingReqs,
                                     const RenderStep* step) {
    SkASSERT(!step->fsUsesStorage());
    SkASSERT(step->numStorageUniforms() > 0);
    RsBindingReqs reqs = to_rs_binding_reqs(bindingReqs);
    std::vector<RsUniformDesc> packed;
    pack_uniforms(step->storageUniforms(), packed);
    std::string out;
    skia_rs_graphite_shaders_emit_step_storage_buffer(
            &reqs, packed.data(), packed.size(), &assign_std_string, &out);
    return out;
}

std::string emit_storage_fallback_texture(const ResourceBindingRequirements& bindingReqs,
                                          const RenderStep* step) {
    if (!step || step->storageUniforms().empty()) {
        return "";
    }
    RsBindingReqs reqs = to_rs_binding_reqs(bindingReqs);
    std::vector<RsUniformDesc> packed;
    pack_uniforms(step->storageUniforms(), packed);
    std::string out;
    skia_rs_graphite_shaders_emit_storage_fallback_texture(
            &reqs, packed.data(), packed.size(), &assign_std_string, &out);
    return out;
}

std::string get_node_texture_samplers(const ResourceBindingRequirements& bindingReqs,
                                      const ShaderNode* node,
                                      int* binding,
                                      TArray<SamplerDesc>* outDescs) {
    std::string result;
    SkSpan<const TextureAndSampler> samplers = node->entry()->fTexturesAndSamplers;
    if (!samplers.empty()) {
#if defined(SK_DEBUG)
        SkSL::String::appendf(&result, "// %d - %s samplers\n",
                              node->keyIndex(), node->entry()->fName);
#endif
        if (outDescs) {
            if (!node->data().empty() && node->entry()->storesSamplerDescData()) {
                skia_rs_graphite_shaders_append_sampler_descs(
                        node->data().data(),
                        node->data().size(),
                        &push_sampler_desc_cb,
                        outDescs);
            } else {
                outDescs->push_back_n(samplers.size());
            }
        }
        for (const TextureAndSampler& t : samplers) {
            result += EmitSamplerLayout(bindingReqs, binding);
            SkSL::String::appendf(&result, " sampler2D %s_%d;\n", t.name(), node->keyIndex());
        }
    }
    for (const ShaderNode* child : node->children()) {
        result += get_node_texture_samplers(bindingReqs, child, binding, outDescs);
    }
    return result;
}

std::string emit_textures_and_samplers(const ResourceBindingRequirements& bindingReqs,
                                       SkSpan<const ShaderNode*> nodes,
                                       int* binding,
                                       TArray<SamplerDesc>* outDescs) {
    std::string result;
    for (const ShaderNode* n : nodes) {
        result += get_node_texture_samplers(bindingReqs, n, binding, outDescs);
    }
    return result;
}

SkSLType sksl_type_for_lifted_expression(
        ShaderSnippet::LiftableExpressionType liftedExpressionType) {
    switch (liftedExpressionType) {
        case ShaderSnippet::LiftableExpressionType::kNone:             return SkSLType::kVoid;
        case ShaderSnippet::LiftableExpressionType::kLocalCoords:      return SkSLType::kFloat2;
        case ShaderSnippet::LiftableExpressionType::kPriorStageOutput: return SkSLType::kHalf4;
    }
    return SkSLType::kVoid;
}

std::string emit_varyings(const RenderStep* step,
                          const char* direction,
                          const RootNodesInfo& roots,
                          SkSpan<const LiftedExpression> liftedExpressions,
                          bool emitSsboIndexVarying,
                          bool emitLocalCoordsVarying) {
    std::string result;
    int location = 0;

    auto appendVarying = [&](const Varying& v, const char* mangleSuffix = "") {
        const char* interpolation = "";
        switch (v.interpolation()) {
            case Interpolation::kPerspective: interpolation = ""; break;
            case Interpolation::kLinear:      interpolation = "noperspective "; break;
            case Interpolation::kFlat:        interpolation = "flat "; break;
        }
        SkSL::String::appendf(&result, "layout(location=%d) %s %s%s %s%s;\n",
                              location++,
                              direction,
                              interpolation,
                              SkSLTypeString(v.gpuType()),
                              v.name(),
                              mangleSuffix);
    };

    if (emitSsboIndexVarying) {
        appendVarying({RenderStep::ssboIndexVarying(), SkSLType::kUInt});
    }
    if (emitLocalCoordsVarying) {
        const auto type = step->usesFloat3LocalCoords() ? SkSLType::kFloat3 : SkSLType::kFloat2;
        appendVarying({"localCoordsVar", type});
    }
    for (const LiftedExpression& expr : liftedExpressions) {
        if (expr.fEmitVarying) {
            const ShaderNode* node = expr.fNode;
            const std::string name = node->getExpressionVaryingName();
            appendVarying({name.c_str(),
                           sksl_type_for_lifted_expression(node->entry()->fLiftableExpressionType),
                           node->entry()->fLiftableExpressionInterpolation});
        }
    }
    for (const Varying& v : step->varyings()) {
        appendVarying(v);
    }
    if (roots.fMeshSpec) {
        for (const SkMeshSpecification::Varying& v :
             SkMeshSpecificationPriv::Varyings(*roots.fMeshSpec)) {
            SkSLType type = SkMeshSpecificationPriv::VaryingTypeAsSLType(v.type);
            appendVarying({v.name.c_str(), type}, MeshRenderStep::kMeshVaryingMangleSuffix);
        }
    }
    return result;
}

void emit_preambles(const ShaderInfo& shaderInfo,
                    SkSpan<const ShaderNode*> nodes,
                    std::string treeLabel,
                    std::string* preamble) {
    for (int i = 0; i < SkTo<int>(nodes.size()); ++i) {
        const ShaderNode* node = nodes[i];
        std::string nodeLabel = std::to_string(i);
        std::string nextLabel = treeLabel.empty() ? nodeLabel : (treeLabel + "<-" + nodeLabel);
        if (node->numChildren() > 0) {
            emit_preambles(shaderInfo, node->children(), nextLabel, preamble);
        }
        std::string nodePreamble = node->entry()->fPreambleGenerator
                                           ? node->entry()->fPreambleGenerator(shaderInfo, node)
                                           : node->generateDefaultPreamble(shaderInfo);
        if (!nodePreamble.empty()) {
#if defined(SK_DEBUG)
            SkSL::String::appendf(preamble, "// [%d]   %s: %s\n",
                                  node->keyIndex(), nextLabel.c_str(), node->entry()->fName);
#endif
            *preamble += nodePreamble + "\n";
        }
    }
}

std::string emit_color_output(BlendFormula::OutputType outputType,
                              const char* outColor,
                              const char* inColor) {
    std::string out;
    skia_rs_graphite_shaders_emit_color_output(
            static_cast<uint8_t>(outputType),
            reinterpret_cast<const uint8_t*>(outColor),
            std::strlen(outColor),
            reinterpret_cast<const uint8_t*>(inColor),
            std::strlen(inColor),
            &assign_std_string,
            &out);
    return out;
}

void collect_lifted_expressions(SkSpan<const ShaderNode*> nodes,
                                const ShaderSnippet::Args& args,
                                std::vector<LiftedExpression>& lifted) {
    for (const ShaderNode* node : nodes) {
        const bool emitVaryingInFS =
                static_cast<bool>(node->requiredFlags() & SnippetRequirementFlags::kLiftExpression);
        const bool emitExpressionInVS =
                emitVaryingInFS ||
                (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression);
        SkASSERT(!emitExpressionInVS || node->entry()->fLiftableExpressionGenerator);

        ShaderSnippet::Args childArgs = args;
        if (emitExpressionInVS && node->entry()->fLiftableExpressionGenerator) {
            lifted.push_back({node, args, emitVaryingInFS});
            switch (node->entry()->fLiftableExpressionType) {
                case ShaderSnippet::LiftableExpressionType::kLocalCoords:
                    childArgs.fFragCoord = node->getExpressionVaryingName();
                    break;
                case ShaderSnippet::LiftableExpressionType::kPriorStageOutput:
                    childArgs.fPriorStageOutput = node->getExpressionVaryingName();
                    break;
                default:
                    SkUNREACHABLE;
            }
        }
        collect_lifted_expressions(node->children(), childArgs, lifted);
    }
}

std::vector<LiftedExpression> collect_lifted_expressions(SkSpan<const ShaderNode*> nodes) {
    std::vector<LiftedExpression> lifted;
    ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
    args.fFragCoord = "stepLocalCoords";
    collect_lifted_expressions(nodes, args, lifted);
    return lifted;
}

}  // anonymous namespace

struct ShaderInfo::SharedGeneratorData {
    SK_ONLY_STACK_ALLOCATABLE;

    SharedGeneratorData(const Caps* caps,
                        const ShaderCodeDictionary* dict,
                        const RuntimeEffectDictionary* rteDict,
                        SkArenaAlloc* alloc,
                        const RenderStep* step,
                        UniquePaintParamsID paintID,
                        const char* uniformSsboIndex)
            : fHasStepUniforms(step->numUniforms() > 0) {
        if (paintID.isValid()) {
            PaintParamsKey key = dict->lookup(paintID);
            SkASSERT(key.isValid());

            constexpr int kFixedVaryings = 2;
            const int availableVaryings =
                    caps->maxVaryings() - kFixedVaryings - step->varyings().size();

            bool canLiftCoords = !step->fragmentColorSkSLLocalCoordsVariable() &&
                                 !step->usesFloat3LocalCoords();
            fRootsInfo =
                    key.getRootNodes(caps, dict, rteDict, alloc, availableVaryings, canLiftCoords);

            fNeedsLocalCoords = fRootsInfo.fSrcColor &&
                                SkToBool(fRootsInfo.fSrcColor->requiredFlags() &
                                         SnippetRequirementFlags::kLocalCoords);
        } else {
            fNeedsLocalCoords = false;
        }

        TArray<Uniform> allStepUniforms;
        for (const Uniform& u : step->uniforms()) {
            allStepUniforms.push_back(u);
        }

        if (fRootsInfo.fMeshSpec) {
            SkASSERT(fHasStepUniforms);
            SkASSERT(fRootsInfo.fMeshShader);
            SkASSERT(step->renderStepID() == RenderStep::RenderStepID::kMesh);
            SkSpan<const Uniform> converted = ShaderCodeDictionary::ConvertRuntimeEffectUniforms(
                    fRootsInfo.fMeshSpec->uniforms(), alloc);
            for (const Uniform& u : converted) {
                allStepUniforms.push_back(u);
            }
        }

        bool vsHasLiftedPaintUniforms = false;
        fLiftedExpr = collect_lifted_expressions(fRootsInfo.fRoots);
        for (const auto& expr : fLiftedExpr) {
            if (!expr.fNode->entry()->fUniforms.empty()) {
                vsHasLiftedPaintUniforms = true;
                break;
            }
        }

        bool needsCombinedBufferVS = fHasStepUniforms || vsHasLiftedPaintUniforms;
        fUseUniformStorageBufferVS = caps->storageBufferSupport() && needsCombinedBufferVS;
        fUseUniformStorageBufferFS = caps->storageBufferSupport() && step->performsShading();
        bool useUniformStorageBuffer = fUseUniformStorageBufferVS || fUseUniformStorageBufferFS;

        int numPaintUniforms = 0;
        int numUnliftedPaintUniforms = 0;
        bool wrotePaintColor = false;
        const ResourceBindingRequirements& bindingReqs = caps->resourceBindingRequirements();

        if (useUniformStorageBuffer) {
            fSharedPreamble = emit_combined_storage_buffer(
                    bindingReqs.fUniformsSetIdx,
                    bindingReqs.fCombinedUniformBufferBinding,
                    fRootsInfo.fRoots,
                    allStepUniforms,
                    &numPaintUniforms,
                    &numUnliftedPaintUniforms,
                    &wrotePaintColor);
        } else {
            fSharedPreamble = emit_combined_uniforms(
                    bindingReqs.fUniformsSetIdx,
                    bindingReqs.fCombinedUniformBufferBinding,
                    bindingReqs.fUniformBufferLayout,
                    fRootsInfo.fRoots,
                    allStepUniforms,
                    &numPaintUniforms,
                    &numUnliftedPaintUniforms,
                    &wrotePaintColor);
        }

        fHasPaintUniforms = numPaintUniforms > 0;
        fHasLiftedPaintUniforms = (numPaintUniforms - numUnliftedPaintUniforms) > 0;
        bool hasUnliftedPaintUniforms = numUnliftedPaintUniforms > 0;

        fHasSsboIndexVarying = useUniformStorageBuffer &&
                               (hasUnliftedPaintUniforms ||
                                (fHasStepUniforms && step->usesUniformsInFragmentSkSL()));

        if (useUniformStorageBuffer && uniformSsboIndex) {
            SkSL::String::appendf(&fSharedPreamble, "uint %s;\n", uniformSsboIndex);
        }
    }

    RootNodesInfo fRootsInfo;
    std::vector<LiftedExpression> fLiftedExpr;
    std::string fSharedPreamble;
    bool fNeedsLocalCoords;
    bool fHasSsboIndexVarying;
    bool fHasStepUniforms;
    bool fHasPaintUniforms;
    bool fHasLiftedPaintUniforms;
    bool fUseUniformStorageBufferVS;
    bool fUseUniformStorageBufferFS;
};

std::unique_ptr<ShaderInfo> ShaderInfo::Make(const Caps* caps,
                                             const ShaderCodeDictionary* dict,
                                             const RuntimeEffectDictionary* rteDict,
                                             const RenderPassDesc& rpDesc,
                                             const RenderStep* step,
                                             UniquePaintParamsID paintID,
                                             TArray<SamplerDesc>* outDescs) {
    bool needsSsboIndex =
            caps->storageBufferSupport() && (step->performsShading() || step->numUniforms() > 0);
    const char* uniformSsboIndex = needsSsboIndex ? "uniformSsboIndex" : nullptr;

    const bool hasFragShader = paintID.isValid() && step->performsShading();

    auto result = std::unique_ptr<ShaderInfo>(new ShaderInfo(
            dict, rteDict, uniformSsboIndex,
            hasFragShader ? rpDesc.fDstReadStrategy : DstReadStrategy::kNoneRequired));

    SkArenaAlloc alloc{256};
    SharedGeneratorData sharedData(
            caps, dict, rteDict, &alloc, step, paintID, result->uniformSsboIndex());
    result->fHasCombinedUniforms = sharedData.fHasStepUniforms || sharedData.fHasPaintUniforms;

    result->fAppendAttrs.reserve_exact(
            step->appendAttributes().size() +
            (sharedData.fRootsInfo.fMeshSpec
                     ? sharedData.fRootsInfo.fMeshSpec->attributes().size()
                     : 0));
    for (const Attribute& renderStepAttr : step->appendAttributes()) {
        result->fAppendAttrs.push_back(renderStepAttr);
    }
    if (sharedData.fRootsInfo.fMeshSpec) {
        for (const SkMeshSpecification::Attribute& specAttr :
             sharedData.fRootsInfo.fMeshSpec->attributes()) {
            result->fAppendAttrs.push_back(Attribute::MakeFromSkMeshAttribute(specAttr));
        }
    }

    SkString paintLabel = dict->idToString(caps, paintID);
    if (hasFragShader) {
        result->generateFragmentSkSL(caps,
                                     dict,
                                     paintLabel.c_str(),
                                     step,
                                     paintID,
                                     rpDesc.fColorAttachment.fFormat,
                                     rpDesc.fWriteSwizzle,
                                     outDescs,
                                     sharedData);
    } else {
        result->fBlendInfo.fWritesColor = false;
    }

    result->fStorageBufferStages |= step->storageBufferStages();

    uint8_t compareOpRaw = 0;
    bool writeEnabled = false;
    skia_rs_graphite_shaders_compute_depth_settings(
            static_cast<uint8_t>(rpDesc.fDepthStencilAttachment.fFormat),
            step->requiresDepth(),
            step->performsShading(),
            &compareOpRaw,
            &writeEnabled);
    DepthSettings depthSettings{static_cast<CompareOp>(compareOpRaw), writeEnabled};
    result->fDepthStencilSettings = {depthSettings, step->stencilSettings()};

    result->generateVertexSkSL(caps, step, sharedData);

    SkString rpLabel = rpDesc.toPipelineLabel();
    SkString swizzleStr = rpDesc.fWriteSwizzle.asString();
    LabelsOutCtx labelCtx{&result->fVSLabel, &result->fFSLabel, &result->fPipelineLabel};
    skia_rs_graphite_shaders_format_labels(
            reinterpret_cast<const uint8_t*>(step->name()),
            std::strlen(step->name()),
            reinterpret_cast<const uint8_t*>(paintLabel.c_str()),
            paintLabel.size(),
            reinterpret_cast<const uint8_t*>(rpLabel.c_str()),
            rpLabel.size(),
            sharedData.fNeedsLocalCoords,
            reinterpret_cast<const uint8_t*>(swizzleStr.c_str()),
            swizzleStr.size(),
            static_cast<uint8_t>(result->fDstReadStrategy),
            &set_vs_label_cb,
            &set_fs_label_cb,
            &set_pipe_label_cb,
            &labelCtx);

    return result;
}

ShaderInfo::ShaderInfo(const ShaderCodeDictionary* shaderCodeDictionary,
                       const RuntimeEffectDictionary* rteDict,
                       const char* uniformSsboIndex,
                       DstReadStrategy dstReadStrategy)
        : fShaderCodeDictionary(shaderCodeDictionary)
        , fRuntimeEffectDictionary(rteDict)
        , fUniformSsboIndex(uniformSsboIndex)
        , fDstReadStrategy(dstReadStrategy) {}

void ShaderInfo::generateFragmentSkSL(const Caps* caps,
                                      const ShaderCodeDictionary* dict,
                                      const char* label,
                                      const RenderStep* step,
                                      UniquePaintParamsID /*paintID*/,
                                      TextureFormat targetFormat,
                                      Swizzle writeSwizzle,
                                      TArray<SamplerDesc>* outDescs,
                                      const SharedGeneratorData& sharedData) {
    SkASSERTF_RELEASE((sharedData.fRootsInfo.fRoots.size() >= 2 &&
                       sharedData.fRootsInfo.fRoots.size() <= 4) &&
                              sharedData.fRootsInfo.fSrcColor &&
                              sharedData.fRootsInfo.fFinalBlend,
                      "root node size = %zu, label = %s",
                      sharedData.fRootsInfo.fRoots.size(), label);

    const ShaderNode* const srcColorRoot = sharedData.fRootsInfo.fSrcColor;
    const ShaderNode* const finalBlendRoot = sharedData.fRootsInfo.fFinalBlend;
    const int32_t finalBlendRootSnippetId = finalBlendRoot->codeSnippetId();
    const ShaderNode* const clipRoot = sharedData.fRootsInfo.fClip;

    Coverage finalCoverage = step->coverage();
    if (finalCoverage == Coverage::kNone && SkToBool(clipRoot)) {
        finalCoverage = Coverage::kSingleChannel;
    }

    bool canUseHw = false;
    if (finalBlendRootSnippetId < kBuiltInCodeSnippetIDCount &&
        finalBlendRootSnippetId >= kFixedBlendIDOffset) {
        SkBlendMode candidate =
                static_cast<SkBlendMode>(finalBlendRootSnippetId - kFixedBlendIDOffset);
        canUseHw = CanUseHardwareBlending(caps, targetFormat, candidate, finalCoverage);
    }

    int32_t resolvedModeRaw = 0;
    uint8_t resolvedDstReadRaw = 0;
    skia_rs_graphite_shaders_resolve_final_blend(
            finalBlendRootSnippetId,
            canUseHw,
            static_cast<uint8_t>(fDstReadStrategy),
            &resolvedModeRaw,
            &resolvedDstReadRaw);
    SkBlendMode finalBlendMode = static_cast<SkBlendMode>(resolvedModeRaw);
    fDstReadStrategy = static_cast<DstReadStrategy>(resolvedDstReadRaw);
    if (fDstReadStrategy != DstReadStrategy::kNoneRequired) {
        SkASSERT(finalBlendMode == SkBlendMode::kSrc);
    }

    auto allReqFlags = srcColorRoot->requiredFlags() | finalBlendRoot->requiredFlags();
    if (clipRoot) {
        allReqFlags |= clipRoot->requiredFlags();
    }

    std::string fsPreamble;
    const ResourceBindingRequirements& bindingReqs = caps->resourceBindingRequirements();
    fsPreamble += emit_intrinsic_constants(bindingReqs);
    fsPreamble += emit_varyings(step, "in",
                                sharedData.fRootsInfo,
                                sharedData.fLiftedExpr,
                                sharedData.fHasSsboIndexVarying,
                                sharedData.fNeedsLocalCoords);

    if (fDstReadStrategy == DstReadStrategy::kReadFromInput) {
        SkASSERT(bindingReqs.fInputAttachmentSetIdx != ResourceBindingRequirements::kUnassigned);
        SkSL::String::appendf(
                &fsPreamble,
                "layout (vulkan, input_attachment_index=%d, set=%d, binding=%d) "
                "subpassInput DstTextureInput;\n",
                0, bindingReqs.fInputAttachmentSetIdx, 0);
    }

    bool useStorageBuffer = caps->storageBufferSupport() &&
                            (allReqFlags & SnippetRequirementFlags::kStorageBuffer);
    SkASSERT(caps->storageBufferSupport() ||
             !SkToBool(allReqFlags & SnippetRequirementFlags::kStorageBuffer));
    if (useStorageBuffer) {
        SkSL::String::appendf(&fsPreamble,
                              "layout (set=%d, binding=%d) readonly buffer FSStorageBuffer {\n"
                              "float %s[];\n"
                              "};\n",
                              bindingReqs.fUniformsSetIdx,
                              bindingReqs.fStorageBufferBinding,
                              ShaderInfo::kStorageBufferName);
        fStorageBufferStages |= PipelineStageFlags::kFragmentShader;
    }

    if (step->fsUsesStorage() && step->numStorageUniforms() > 0) {
        if (caps->storageBufferSupport()) {
            fsPreamble += emit_step_storage_buffer(bindingReqs, step);
        } else {
            fsPreamble += emit_storage_fallback_texture(bindingReqs, step);
        }
        fStorageBufferStages |= PipelineStageFlags::kFragmentShader;
    }

    const bool useDstSampler = fDstReadStrategy == DstReadStrategy::kTextureCopy ||
                               fDstReadStrategy == DstReadStrategy::kTextureSample;
    {
        int binding = 0;
        fsPreamble += emit_textures_and_samplers(
                bindingReqs, sharedData.fRootsInfo.fRoots, &binding, outDescs);
        int paintTextureCount = binding;
        if (step->hasTextures()) {
            fsPreamble += step->texturesAndSamplersSkSL(bindingReqs, &binding);
            if (outDescs) {
                int renderStepSamplerCount = bindingReqs.fSeparateTextureAndSamplerBinding
                                                     ? (binding - paintTextureCount) / 2
                                                     : binding - paintTextureCount;
                outDescs->push_back_n(renderStepSamplerCount);
            }
        }
        if (useDstSampler) {
            fsPreamble += EmitSamplerLayout(bindingReqs, &binding);
            fsPreamble += " sampler2D dstSampler;";
            if (outDescs) {
                outDescs->push_back({});
            }
        }
        fNumFragmentTexturesAndSamplers = binding;
    }

    emit_preambles(*this, sharedData.fRootsInfo.fRoots, "", &fsPreamble);
    if (sharedData.fRootsInfo.fMeshShader) {
        fsPreamble += ShaderCodeDictionary::GenerateMeshFSPreamble(
                *this, sharedData.fRootsInfo.fMeshShader);
    }

    std::string mainBody = "void main() {";
    if (sharedData.fHasSsboIndexVarying) {
        SkSL::String::appendf(&mainBody, "%s = %s;\n",
                              this->uniformSsboIndex(), RenderStep::ssboIndexVarying());
    }

    if (srcColorRoot->requiredFlags() & SnippetRequirementFlags::kPrimitiveColor) {
        SkASSERT(step->emitsPrimitiveColor());
        mainBody += "half4 primitiveColor;";
        mainBody += step->fragmentColorSkSL(sharedData.fRootsInfo);
    } else if (step->fragmentColorSkSLLocalCoordsVariable()) {
        mainBody += step->fragmentColorSkSL(sharedData.fRootsInfo);
    }

    ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
    if (step->fragmentColorSkSLLocalCoordsVariable()) {
        args.fFragCoord = step->fragmentColorSkSLLocalCoordsVariable();
    } else if (sharedData.fNeedsLocalCoords && step->usesFloat3LocalCoords()) {
        mainBody += "float2 perspLocalCoords = localCoordsVar.xy / localCoordsVar.z;";
        args.fFragCoord = "perspLocalCoords";
    } else {
        args.fFragCoord = "localCoordsVar";
    }

    args.fPriorStageOutput = srcColorRoot->invokeAndAssign(*this, args, &mainBody);

    if (fDstReadStrategy != DstReadStrategy::kNoneRequired) {
        mainBody += "half4 dstColor;";
        if (useDstSampler) {
            mainBody += "dstColor = sample(dstSampler,"
                        "dstReadBounds.zw*(sk_FragCoord.xy - dstReadBounds.xy));";
        } else if (fDstReadStrategy == DstReadStrategy::kReadFromInput) {
#if defined(SK_DEBUG)
            mainBody += "// Read color from input attachment\n";
#endif
            mainBody += "dstColor = subpassLoad(DstTextureInput);\n";
        } else {
            SkASSERT(fDstReadStrategy == DstReadStrategy::kFramebufferFetch);
            mainBody += "dstColor = sk_LastFragColor;";
        }
        args.fBlenderDstColor = "dstColor";
        args.fPriorStageOutput = finalBlendRoot->invokeAndAssign(*this, args, &mainBody);
    }

    if (writeSwizzle != Swizzle::RGBA()) {
        SkSL::String::appendf(&mainBody, "%s = %s.%s;",
                              args.fPriorStageOutput.c_str(),
                              args.fPriorStageOutput.c_str(),
                              writeSwizzle.asString().c_str());
    }

    if (finalCoverage == Coverage::kNone) {
        fBlendInfo = lookup_blend_info(finalBlendMode);
        SkSL::String::appendf(&mainBody, "sk_FragColor = %s;", args.fPriorStageOutput.c_str());
    } else {
        if (sharedData.fUseUniformStorageBufferFS && sharedData.fHasStepUniforms) {
            mainBody +=
                    emit_uniforms_from_storage_buffer(this->uniformSsboIndex(), step->uniforms());
        }

        mainBody += "half4 outputCoverage = half4(1);";
        if (step->coverage() != Coverage::kNone) {
            mainBody += step->fragmentCoverageSkSL();
        }

        if (clipRoot) {
            mainBody += "float2 devCoord = sk_FragCoord.xy - viewport.xy;";
            args.fFragCoord = "devCoord";
            std::string clipBlockOutput = clipRoot->invokeAndAssign(*this, args, &mainBody);
            SkSL::String::appendf(&mainBody, "outputCoverage *= %s.a;", clipBlockOutput.c_str());
        }

        const char* outColor = args.fPriorStageOutput.c_str();
        if (fDstReadStrategy != DstReadStrategy::kNoneRequired) {
            if (useDstSampler) {
                mainBody += "if (all(lessThanEqual(outputCoverage.rgb, half3(0)))) {"
                            "discard;"
                            "}";
            }
            fBlendInfo = lookup_blend_info(finalBlendMode);
            SkSL::String::appendf(
                    &mainBody,
                    "sk_FragColor = %s * outputCoverage + dstColor * (1.0 - outputCoverage);",
                    outColor);
            if (finalCoverage == Coverage::kLCD) {
                SkSL::String::appendf(
                        &mainBody,
                        "half3 lerpRGB = mix(dstColor.aaa, %s.aaa, outputCoverage.rgb);"
                        "sk_FragColor.a = max(max(lerpRGB.r, lerpRGB.g), lerpRGB.b);",
                        outColor);
            }
        } else {
            if (finalBlendMode > SkBlendMode::kLastCoeffMode) {
                SkASSERT(finalCoverage == Coverage::kSingleChannel);
                fBlendInfo = lookup_blend_info(finalBlendMode);
                mainBody += emit_color_output(
                        BlendFormula::OutputType::kModulate_OutputType, "sk_FragColor", outColor);
            } else {
                BlendFormula coverageBlendFormula =
                        finalCoverage == Coverage::kLCD
                                ? skgpu::GetLCDBlendFormula(finalBlendMode)
                                : skgpu::GetBlendFormula(false, true, finalBlendMode);
                fBlendInfo = {coverageBlendFormula.equation(),
                              coverageBlendFormula.srcCoeff(),
                              coverageBlendFormula.dstCoeff(),
                              SK_PMColor4fTRANSPARENT,
                              coverageBlendFormula.modifiesDst()};
                if (finalCoverage == Coverage::kLCD) {
                    mainBody += "outputCoverage.a = max(max(outputCoverage.r, "
                                "outputCoverage.g), "
                                "outputCoverage.b);";
                }
                mainBody += emit_color_output(
                        coverageBlendFormula.primaryOutput(), "sk_FragColor", outColor);
                if (coverageBlendFormula.hasSecondaryOutput()) {
                    SkASSERT(caps->shaderCaps()->fDualSourceBlendingSupport);
                    mainBody += emit_color_output(
                            coverageBlendFormula.secondaryOutput(),
                            "sk_SecondaryFragColor",
                            outColor);
                }
            }
        }
    }
    mainBody += "}\n";

    SkASSERT(fFragmentSkSL.empty());
    fFragmentSkSL.reserve(
            sharedData.fSharedPreamble.size() + fsPreamble.size() + mainBody.size() + 2);
    fFragmentSkSL = sharedData.fSharedPreamble;
    fFragmentSkSL += "\n";
    fFragmentSkSL += fsPreamble;
    fFragmentSkSL += "\n";
    fFragmentSkSL += mainBody;
}

void ShaderInfo::generateVertexSkSL(const Caps* caps,
                                    const RenderStep* step,
                                    const SharedGeneratorData& sharedData) {
    const ResourceBindingRequirements& bindingReqs = caps->resourceBindingRequirements();
    std::string vsPreamble = emit_intrinsic_constants(bindingReqs);
    vsPreamble += emit_varyings(step, "out",
                                sharedData.fRootsInfo,
                                sharedData.fLiftedExpr,
                                sharedData.fHasSsboIndexVarying,
                                sharedData.fNeedsLocalCoords);

    if (step->vsUsesStorage() && step->numStorageUniforms() > 0) {
        if (caps->storageBufferSupport()) {
            vsPreamble += emit_step_storage_buffer(bindingReqs, step);
        } else {
            vsPreamble += emit_storage_fallback_texture(bindingReqs, step);
        }
        fStorageBufferStages |= PipelineStageFlags::kVertexShader;
    }

    SkSpan<const Attribute> staticAttrs = step->staticAttributes();
    SkSpan<const Attribute> appendAttrs =
            this->appendAttributes().empty() ? step->appendAttributes() : this->appendAttributes();
    if (!staticAttrs.empty() || !appendAttrs.empty()) {
        int attr = 0;
        auto add_attrs = [&vsPreamble, &attr](SkSpan<const Attribute> attrs) {
            for (auto a : attrs) {
                SkSL::String::appendf(&vsPreamble, "layout(location=%d) in ", attr++);
                vsPreamble.append(SkSLTypeString(a.gpuType()));
                SkSL::String::appendf(&vsPreamble, " %s;\n", a.name());
            }
        };
        if (!staticAttrs.empty()) {
#if defined(SK_DEBUG)
            vsPreamble.append("// static attrs\n");
#endif
            add_attrs(staticAttrs);
        }
        if (!appendAttrs.empty()) {
#if defined(SK_DEBUG)
            vsPreamble.append("// append attrs\n");
#endif
            add_attrs(appendAttrs);
        }
    }

    if (sharedData.fRootsInfo.fMeshShader) {
        vsPreamble += ShaderCodeDictionary::GenerateMeshVSPreamble(
                *this, sharedData.fRootsInfo.fMeshShader);
    }

    std::string mainBody = "void main() {";
    const char* type = step->usesFloat3LocalCoords() ? "float3" : "float2";
    SkSL::String::appendf(&mainBody, "%s stepLocalCoords = %s(0);", type, type);

    if (sharedData.fUseUniformStorageBufferVS) {
        SkSL::String::appendf(&mainBody, "%s = %s;\n",
                              this->uniformSsboIndex(), RenderStep::ssboIndexAttribute());
        if (sharedData.fHasStepUniforms) {
            mainBody +=
                    emit_uniforms_from_storage_buffer(this->uniformSsboIndex(), step->uniforms());
        }
    }

    mainBody += step->vertexSkSL(sharedData.fRootsInfo);
    mainBody += "sk_Position = float4(viewport.zw*devPosition.xy - sign(viewport.zw)*devPosition.ww,"
                "devPosition.zw);";

    if (sharedData.fNeedsLocalCoords) {
        mainBody += "localCoordsVar = stepLocalCoords;";
    }

    if (!sharedData.fLiftedExpr.empty()) {
        for (const LiftedExpression& expr : sharedData.fLiftedExpr) {
            const ShaderNode* node = expr.fNode;
            const char* typeStr =
                    expr.fEmitVarying
                            ? ""
                            : SkSLTypeString(sksl_type_for_lifted_expression(
                                      node->entry()->fLiftableExpressionType));
            const std::string varName = node->getExpressionVaryingName();
            std::string expression =
                    node->entry()->fLiftableExpressionGenerator(*this, node, expr.fArgs);
            SkSL::String::appendf(
                    &mainBody, "%s %s = %s;", typeStr, varName.c_str(), expression.c_str());
        }
    }

    if (sharedData.fHasSsboIndexVarying) {
        if (sharedData.fUseUniformStorageBufferVS) {
            SkSL::String::appendf(&mainBody, "%s = %s;",
                                  RenderStep::ssboIndexVarying(), this->uniformSsboIndex());
        } else {
            SkSL::String::appendf(&mainBody, "%s = %s;",
                                  RenderStep::ssboIndexVarying(), RenderStep::ssboIndexAttribute());
        }
    }

    mainBody += "}";

    SkASSERT(fVertexSkSL.empty());
    fVertexSkSL.reserve(
            sharedData.fSharedPreamble.size() + vsPreamble.size() + mainBody.size() + 2);
    fVertexSkSL = sharedData.fSharedPreamble;
    fVertexSkSL += "\n";
    fVertexSkSL += vsPreamble;
    fVertexSkSL += "\n";
    fVertexSkSL += mainBody;
}

#if defined(GPU_TEST_UTILS)
std::string ShaderInfo::EmitStorageFallbackTexture(const ResourceBindingRequirements& bindingReqs,
                                                   const RenderStep* step) {
    return emit_storage_fallback_texture(bindingReqs, step);
}
#endif

}  // namespace skgpu::graphite
