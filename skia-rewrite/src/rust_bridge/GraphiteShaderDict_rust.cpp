/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing:
//   src/gpu/graphite/ShaderCodeDictionary.cpp, ShaderInfo.cpp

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
#include "src/rust_bridge/gen/skia_rs_graphite_shaders.h"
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

static_assert(skgpu::graphite::kBuiltInCodeSnippetIDCount == 87 &&
              skgpu::graphite::kFixedBlendIDOffset == 58);
static_assert(static_cast<int>(skgpu::graphite::BuiltInCodeSnippetID::kLast) <
              kSkiaBuiltInReservedCnt);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kFramebufferFetch) == 4);
static_assert(static_cast<int>(SkRuntimeEffect::Uniform::Type::kFloat) == 0 &&
              static_cast<int>(SkRuntimeEffect::Uniform::Type::kInt4) == 10 &&
              SkRuntimeEffect::Uniform::kHalfPrecision_Flag == 0x10);

namespace {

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
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(ptr), len);
}

static void push_sampler_desc_cb(void* ctx, uint32_t desc, uint32_t fmt, uint32_t ext_msb) {
    static_cast<TArray<skgpu::graphite::SamplerDesc>*>(ctx)->push_back(
            skgpu::graphite::SamplerDesc(desc, fmt, ext_msb));
}

struct LabelsOutCtx { std::string *vs, *fs, *pipe; };
static void set_vs_label_cb(void* c, const uint8_t* p, size_t n) {
    static_cast<LabelsOutCtx*>(c)->vs->assign(reinterpret_cast<const char*>(p), n);
}
static void set_fs_label_cb(void* c, const uint8_t* p, size_t n) {
    static_cast<LabelsOutCtx*>(c)->fs->assign(reinterpret_cast<const char*>(p), n);
}
static void set_pipe_label_cb(void* c, const uint8_t* p, size_t n) {
    static_cast<LabelsOutCtx*>(c)->pipe->assign(reinterpret_cast<const char*>(p), n);
}

static inline const uint8_t* u8_ptr(const char* s) { return reinterpret_cast<const uint8_t*>(s); }

}  // anonymous namespace

namespace skgpu::graphite {

namespace {

const char* add_text_to_arena(std::string_view text, SkArenaAlloc* arena) {
    char* dst = arena->makeArrayDefault<char>(text.size() + 1);
    SK_UNSAFE_TODO(memcpy(dst, text.data(), text.size()));
    SK_UNSAFE_TODO(dst[text.size()] = '\0');
    return dst;
}

std::string get_storage_buffer_access(const char* ssboIndex, const char* uniformName) {
    return SK_UNSAFE_TODO(
            SkSL::String::printf("combinedUniformData[%s].%s", ssboIndex, uniformName));
}

std::string get_mangled_name(const std::string& base, int suffix) {
    std::string out;
    skia_rs_graphite_shaders_mangle_name(u8_ptr(base.data()), base.size(), suffix,
                                         &assign_std_string, &out);
    return out;
}

std::string get_mangled_uniform_name(const ShaderInfo& si, const Uniform& u, int suffix) {
    const char* ssbo = si.uniformSsboIndex();
    const char* name = u.name();
    std::string out;
    skia_rs_graphite_shaders_mangle_uniform(
            u8_ptr(ssbo), ssbo ? std::strlen(ssbo) : 0,
            u8_ptr(name), std::strlen(name), u.isPaintColor(), suffix, &assign_std_string, &out);
    return out;
}

std::string stitch_csv(SkSpan<const std::string> args) {
    std::string code;
    const char* sep = "";
    for (const std::string& a : args) { code += sep; code += a; sep = ", "; }
    return code;
}

void append_defaults(TArray<std::string>* list, const ShaderNode* node,
                     const ShaderSnippet::Args* args) {
    auto f = node->requiredFlags();
    if (f & SnippetRequirementFlags::kPriorStageOutput)
        list->push_back(args ? args->fPriorStageOutput.c_str() : "half4 inColor");
    if (f & SnippetRequirementFlags::kBlenderDstColor)
        list->push_back(args ? args->fBlenderDstColor.c_str() : "half4 destColor");
    if (f & SnippetRequirementFlags::kLocalCoords)
        list->push_back(args ? args->fFragCoord.c_str() : "float2 pos");
    if (f & SnippetRequirementFlags::kPrimitiveColor)
        list->push_back(args ? "primitiveColor" : "half4 primitiveColor");
}

void append_uniforms(TArray<std::string>* list, const ShaderInfo& si,
                     const ShaderNode* node, SkSpan<const std::string> childOutputs) {
    const ShaderSnippet* entry = node->entry();
    if (entry->fUniformStructName) {
        std::string ref = "node_" + std::to_string(node->keyIndex());
        if (si.uniformSsboIndex()) ref = get_storage_buffer_access(si.uniformSsboIndex(), ref.c_str());
        list->push_back(std::move(ref));
    } else {
        for (const Uniform& u : entry->fUniforms) {
            list->push_back(get_mangled_uniform_name(si, u, node->keyIndex()));
        }
    }
    for (const TextureAndSampler& t : entry->fTexturesAndSamplers) {
        list->push_back(get_mangled_name(t.name(), node->keyIndex()));
    }
    if (node->requiredFlags() & SnippetRequirementFlags::kStorageBuffer) {
        list->push_back(ShaderInfo::kStorageBufferName);
    }
    if (!childOutputs.empty()) list->push_back_n(childOutputs.size(), childOutputs.data());
}

std::string invoke_node(const ShaderInfo& si, const ShaderNode* node,
                        const ShaderSnippet::Args& args) {
    std::string fn;
    STArray<3, std::string> params;
    if (node->numChildren() == 0 && node->entry()->fStaticFunctionName) {
        fn = node->entry()->fStaticFunctionName;
        append_defaults(&params, node, &args);
        append_uniforms(&params, si, node, {});
    } else {
        fn = get_mangled_name(node->entry()->fName, node->keyIndex());
        append_defaults(&params, node, &args);
    }
    return SkSL::String::printf("%s(%s)", fn.c_str(), stitch_csv(params).c_str());
}

std::string emit_helper_declaration(const ShaderNode* node) {
    const char* name = node->entry()->fName;
    std::string out;
    skia_rs_graphite_shaders_emit_helper_decl(
            u8_ptr(name), std::strlen(name), node->keyIndex(),
            static_cast<uint32_t>(node->requiredFlags().value()), &assign_std_string, &out);
    return out;
}

std::string GenerateSolidColorExpression(const ShaderInfo& si, const ShaderNode* node,
                                         const ShaderSnippet::Args&) {
    return SkSL::String::printf(
            "half4(%s)", get_mangled_uniform_name(si, node->entry()->fUniforms[0], node->keyIndex()).c_str());
}

std::string GenerateSolidColorPreamble(const ShaderInfo& si, const ShaderNode* node) {
    std::string code = emit_helper_declaration(node) + " {return ";
    if (node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) {
        code += node->getExpressionVaryingName();
    } else if (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression) {
        code += "half4(0)";
    } else {
        code += GenerateSolidColorExpression(si, node, ShaderSnippet::kDefaultArgs);
    }
    return code + ";}";
}

std::string GenerateLocalMatrixExpression(const ShaderInfo& si, const ShaderNode* node,
                                          const ShaderSnippet::Args& args) {
    std::string u0 = get_mangled_uniform_name(si, node->entry()->fUniforms[0], node->keyIndex());
    std::string u1 = get_mangled_uniform_name(si, node->entry()->fUniforms[1], node->keyIndex());
    std::string out;
    skia_rs_graphite_shaders_format_local_matrix_expr(
            u8_ptr(u0.data()), u0.size(), u8_ptr(u1.data()), u1.size(),
            u8_ptr(args.fFragCoord.data()), args.fFragCoord.size(), &assign_std_string, &out);
    return out;
}

std::string GenerateCoordNormalizeExpression(const ShaderInfo& si, const ShaderNode* node,
                                             const ShaderSnippet::Args& args) {
    std::string u = get_mangled_uniform_name(si, node->entry()->fUniforms[0], node->keyIndex());
    return SkSL::String::printf("(%s * %s)", u.c_str(), args.fFragCoord.c_str());
}

std::string GenerateCoordManipulationPreamble(const ShaderInfo& si, const ShaderNode* node) {
    SkASSERT(node->numChildren() == 1);
    std::string persp;
    const auto& defArgs = ShaderSnippet::kDefaultArgs;
    ShaderSnippet::Args localArgs = defArgs;
    if (node->child(0)->requiredFlags() & SnippetRequirementFlags::kLocalCoords) {
        std::string ctrl = get_mangled_uniform_name(si, node->entry()->fUniforms[0], node->keyIndex());
        const int cid = node->codeSnippetId();
        if (cid == (int)BuiltInCodeSnippetID::kLocalMatrixShader ||
            cid == (int)BuiltInCodeSnippetID::kCoordNormalizeShader) {
            if (node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) {
                localArgs.fFragCoord = node->getExpressionVaryingName();
            } else if (!(node->requiredFlags() & SnippetRequirementFlags::kOmitExpression)) {
                localArgs.fFragCoord = (cid == (int)BuiltInCodeSnippetID::kLocalMatrixShader)
                        ? GenerateLocalMatrixExpression(si, node, defArgs)
                        : GenerateCoordNormalizeExpression(si, node, defArgs);
            }
        } else if (cid == (int)BuiltInCodeSnippetID::kLocalMatrixShaderPersp) {
            persp = SkSL::String::printf("float3 perspCoord = %s * %s.xy1;",
                                         ctrl.c_str(), defArgs.fFragCoord.c_str());
            localArgs.fFragCoord = "perspCoord.xy / perspCoord.z";
        } else {
            SkASSERT(cid == (int)BuiltInCodeSnippetID::kCoordClampShader);
            localArgs.fFragCoord = SkSL::String::printf("clamp(%s, %s.LT, %s.RB)",
                                                        defArgs.fFragCoord.c_str(),
                                                        ctrl.c_str(), ctrl.c_str());
        }
    }
    return SkSL::String::printf("%s { %s return %s; }", emit_helper_declaration(node).c_str(),
                                persp.c_str(), invoke_node(si, node->child(0), localArgs).c_str());
}

std::string GenerateComposePreamble(const ShaderInfo& si, const ShaderNode* node) {
    SkASSERT(node->numChildren() >= 2);
    const ShaderNode* outer = node->child(node->numChildren() - 1);
    const auto& defArgs = ShaderSnippet::kDefaultArgs;
    ShaderSnippet::Args outerArgs = defArgs;
    int child = 0;
    if (outer->requiredFlags() & SnippetRequirementFlags::kLocalCoords)
        outerArgs.fFragCoord = invoke_node(si, node->child(child++), defArgs);
    if (outer->requiredFlags() & SnippetRequirementFlags::kPriorStageOutput)
        outerArgs.fPriorStageOutput = invoke_node(si, node->child(child++), defArgs);
    if (outer->requiredFlags() & SnippetRequirementFlags::kBlenderDstColor)
        outerArgs.fBlenderDstColor = invoke_node(si, node->child(child++), defArgs);
    return SkSL::String::printf("%s { return %s; }", emit_helper_declaration(node).c_str(),
                                invoke_node(si, outer, outerArgs).c_str());
}

std::string NoopPreamble(const ShaderInfo&, const ShaderNode*) { return ""; }

class BasePipelineCallbacks : public SkSL::PipelineStage::Callbacks {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    BasePipelineCallbacks(const ShaderInfo* si, const ShaderNode* node)
            : fShaderInfo(si), fNode(node) {}
    std::string sampleShader(int index, std::string coords) override {
        ShaderSnippet::Args a = ShaderSnippet::kDefaultArgs;
        a.fFragCoord = std::move(coords);
        return invoke_node(*fShaderInfo, fNode->child(index), a);
    }
    std::string sampleColorFilter(int index, std::string color) override {
        ShaderSnippet::Args a = ShaderSnippet::kDefaultArgs;
        a.fPriorStageOutput = std::move(color);
        return invoke_node(*fShaderInfo, fNode->child(index), a);
    }
    std::string sampleBlender(int index, std::string src, std::string dst) override {
        ShaderSnippet::Args a = ShaderSnippet::kDefaultArgs;
        a.fPriorStageOutput = std::move(src);
        a.fBlenderDstColor = std::move(dst);
        return invoke_node(*fShaderInfo, fNode->child(index), a);
    }
protected:
    const ShaderInfo* fShaderInfo;
    const ShaderNode* fNode;
};

class GraphitePipelineCallbacks : public BasePipelineCallbacks {
public:
    GraphitePipelineCallbacks(const ShaderInfo& si, const ShaderNode* node,
                              std::string* preamble, [[maybe_unused]] const SkRuntimeEffect* e)
            : BasePipelineCallbacks(&si, node), fPreamble(preamble) {}
    std::string declareUniform(const SkSL::VarDeclaration* d) override {
        std::string r = get_mangled_name(std::string(d->var()->name()), fNode->keyIndex());
        return fShaderInfo->uniformSsboIndex()
                ? get_storage_buffer_access(fShaderInfo->uniformSsboIndex(), r.c_str()) : r;
    }
    void defineFunction(const char* decl, const char* body, bool isMain) override {
        if (isMain) {
            SkSL::String::appendf(fPreamble, "%s { %s }",
                                  emit_helper_declaration(fNode).c_str(), body);
        } else {
            SkSL::String::appendf(fPreamble, "%s {%s}\n", decl, body);
        }
    }
    void declareFunction(const char* d) override { *fPreamble += d; }
    void defineStruct(const char* d) override { *fPreamble += d; }
    void declareGlobal(const char* d) override { *fPreamble += d; }
    std::string toLinearSrgb(std::string c) override { return colorXform(c, 2); }
    std::string fromLinearSrgb(std::string c) override { return colorXform(c, 1); }
    std::string getMangledName(const char* n) override {
        return get_mangled_name(n, fNode->keyIndex());
    }
private:
    std::string colorXform(const std::string& color, int offsetFromEnd) {
        ShaderSnippet::Args a = ShaderSnippet::kDefaultArgs;
        a.fPriorStageOutput = SkSL::String::printf("(%s).rgb1", color.c_str());
        return SkSL::String::printf(
                "(%s).rgb",
                invoke_node(*fShaderInfo, fNode->child(fNode->numChildren() - offsetFromEnd), a).c_str());
    }
    std::string* fPreamble;
};

class MeshProgramCallbacks : public BasePipelineCallbacks {
public:
    MeshProgramCallbacks(std::string mainFn, const ShaderInfo* si, const ShaderNode* node)
            : BasePipelineCallbacks(si, node), fMainFn(std::move(mainFn)) {}
    std::string getMainName() override { return fMainFn; }
    void defineFunction(const char* decl, const char* body, bool) override {
        fPreamble += SK_UNSAFE_TODO(SkSL::String::printf("%s {\n %s }\n", decl, body));
    }
    void declareFunction(const char*) override {}
    void defineStruct(const char* d) override { fPreamble.append(d).append("\n"); }
    void declareGlobal(const char* d) override { fPreamble.append(d).append("\n"); }
    std::string declareUniform(const SkSL::VarDeclaration* d) override {
        std::string u(d->var()->name());
        return (fShaderInfo && fShaderInfo->uniformSsboIndex())
                ? get_storage_buffer_access(fShaderInfo->uniformSsboIndex(), u.c_str()) : u;
    }
    std::string toLinearSrgb(std::string) override { SK_ABORT("Color transform intrinsics not allowed."); }
    std::string fromLinearSrgb(std::string) override { SK_ABORT("Color transform intrinsics not allowed."); }
    std::string fPreamble;
    std::string fMainFn;
};

std::string GenerateRuntimeShaderPreamble(const ShaderInfo& si, const ShaderNode* node) {
    const int id = node->codeSnippetId();
    SkASSERT(id >= kBuiltInCodeSnippetIDCount);
    const SkRuntimeEffect* effect =
            IsSkiaKnownRuntimeEffect(id) ? GetKnownRuntimeEffect(static_cast<StableKey>(id))
          : IsViableUserDefinedKnownRuntimeEffect(id)
                  ? si.shaderCodeDictionary()->getUserDefinedKnownRuntimeEffect(id)
                  : si.runtimeEffectDictionary()->find(id);
    SkASSERT(effect);
    const auto& a = ShaderSnippet::kDefaultArgs;
    std::string preamble;
    GraphitePipelineCallbacks cbs{si, node, &preamble, effect};
    SkSL::PipelineStage::ConvertProgram(SkRuntimeEffectPriv::Program(*effect),
                                        a.fFragCoord.c_str(), a.fPriorStageOutput.c_str(),
                                        a.fBlenderDstColor.c_str(), &cbs);
    return preamble;
}

std::string generate_mesh_preamble(const ShaderInfo& si, const ShaderNode* node, bool isVS) {
    const SkMeshSpecification* spec = si.runtimeEffectDictionary()->findMeshSpec(node->codeSnippetId());
    SkASSERT(spec);
    const SkSL::Program* prog = isVS ? SkMeshSpecificationPriv::VS(*spec)
                                     : SkMeshSpecificationPriv::FS(*spec);
    MeshProgramCallbacks cbs(isVS ? MeshRenderStep::kMeshVSMainName
                                  : MeshRenderStep::kMeshFSMainName, &si, node);
    SkSL::PipelineStage::ConvertProgram(*prog, nullptr, nullptr, nullptr, &cbs);
    return cbs.fPreamble;
}

bool all_sample_usages_are_passthrough(const SkRuntimeEffect* e) {
    for (size_t i = 0; i < e->children().size(); ++i) {
        if (!SkRuntimeEffectPriv::ChildSampleUsage(e, i).isPassThrough()) return false;
    }
    return true;
}

}  // anonymous namespace

const ShaderSnippet::Args ShaderSnippet::kDefaultArgs = {"inColor", "destColor", "pos"};

std::string ShaderNode::generateDefaultPreamble(const ShaderInfo& si) const {
    if (this->numChildren() == 0) return "";
    std::string code = emit_helper_declaration(this) + " {";
    STArray<2, std::string> childVars;
    for (const ShaderNode* c : this->children()) {
        childVars.push_back(c->invokeAndAssign(si, ShaderSnippet::kDefaultArgs, &code));
    }
    STArray<3, std::string> params;
    append_defaults(&params, this, &ShaderSnippet::kDefaultArgs);
    append_uniforms(&params, si, this, childVars);
    SkSL::String::appendf(&code, "return %s(%s);}",
                          this->entry()->fStaticFunctionName, stitch_csv(params).c_str());
    return code;
}

std::string ShaderNode::invokeAndAssign(const ShaderInfo& si,
                                        const ShaderSnippet::Args& args,
                                        std::string* body) const {
    std::string expr = invoke_node(si, this, args);
    std::string var = get_mangled_name("outColor", this->keyIndex());
#if defined(SK_DEBUG)
    SkSL::String::appendf(body, "// [%d] %s\nhalf4 %s = %s;",
                          this->keyIndex(), this->entry()->fName, var.c_str(), expr.c_str());
#else
    SkSL::String::appendf(body, "half4 %s = %s;", var.c_str(), expr.c_str());
#endif
    return var;
}

std::string ShaderNode::getExpressionVaryingName() const {
    const char* name = this->entry()->fName;
    std::string out;
    skia_rs_graphite_shaders_expression_varying_name(
            u8_ptr(name), std::strlen(name), this->keyIndex(), &assign_std_string, &out);
    return out;
}

UniquePaintParamsID ShaderCodeDictionary::findOrCreate(PaintParamsKeyBuilder* b) {
    AutoLockBuilderAsKey view{b};
    return this->findOrCreate(*view);
}

UniquePaintParamsID ShaderCodeDictionary::findOrCreate(const PaintParamsKey& ppk) {
    if (!ppk.isValid()) return UniquePaintParamsID::Invalid();
    SkAutoSpinlock lock{fSpinLock};
    if (UniquePaintParamsID* existing = fPaintKeyToID.find(ppk)) {
        SkASSERT(fIDToPaintKey[existing->asUInt()] == ppk);
        return *existing;
    }
    PaintParamsKey key = ppk.clone(&fArena);
    UniquePaintParamsID id{SkTo<uint32_t>(fIDToPaintKey.size())};
    fPaintKeyToID.set(key, id);
    fIDToPaintKey.push_back(key);
    return id;
}

PaintParamsKey ShaderCodeDictionary::lookup(UniquePaintParamsID codeID) const {
    if (!codeID.isValid()) return PaintParamsKey::Invalid();
    SkAutoSpinlock lock{fSpinLock};
    SkASSERT(codeID.asUInt() < SkTo<uint32_t>(fIDToPaintKey.size()));
    return fIDToPaintKey[codeID.asUInt()];
}

const ShaderSnippet* ShaderCodeDictionary::getEntry(int id) const {
    if (id < 0) return nullptr;
    if (id < kBuiltInCodeSnippetIDCount) return &fBuiltInCodeSnippets[id];
    SkAutoSpinlock lock{fSpinLock};
    if (IsSkiaKnownRuntimeEffect(id)) {
        int idx = id - kSkiaKnownRuntimeEffectsStart;
        SkASSERT(fKnownRuntimeEffectCodeSnippets[idx].fPreambleGenerator);
        return &fKnownRuntimeEffectCodeSnippets[idx];
    }
    if (IsViableUserDefinedKnownRuntimeEffect(id)) {
        int idx = id - kUserDefinedKnownRuntimeEffectsStart;
        if (idx >= fUserDefinedKnownCodeSnippets.size()) return nullptr;
        SkASSERT(fUserDefinedKnownCodeSnippets[idx].fPreambleGenerator);
        return &fUserDefinedKnownCodeSnippets[idx];
    }
    if (IsUserDefinedRuntimeEffect(id)) {
        int idx = id - kUnknownRuntimeEffectIDStart;
        if (idx < SkTo<int>(fUserDefinedCodeSnippets.size())) return &fUserDefinedCodeSnippets[idx];
    }
    return nullptr;
}

const SkRuntimeEffect* ShaderCodeDictionary::getUserDefinedKnownRuntimeEffect(int id) const {
    if (id < 0 || !IsViableUserDefinedKnownRuntimeEffect(id)) return nullptr;
    int idx = id - kUserDefinedKnownRuntimeEffectsStart;
    return idx < fUserDefinedKnownRuntimeEffects.size()
            ? fUserDefinedKnownRuntimeEffects[idx].get() : nullptr;
}

std::string ShaderCodeDictionary::GenerateMeshVSPreamble(const ShaderInfo& si, const ShaderNode* n) {
    return generate_mesh_preamble(si, n, true);
}
std::string ShaderCodeDictionary::GenerateMeshFSPreamble(const ShaderInfo& si, const ShaderNode* n) {
    return generate_mesh_preamble(si, n, false);
}

#if defined(SK_DEBUG)
bool ShaderCodeDictionary::isValidID(int id) const {
    if (id < 0) return false;
    if (id < kBuiltInCodeSnippetIDCount || IsSkiaKnownRuntimeEffect(id) ||
        this->isUserDefinedKnownRuntimeEffect(id)) return true;
    SkAutoSpinlock lock{fSpinLock};
    return IsUserDefinedRuntimeEffect(id) &&
           (id - kUnknownRuntimeEffectIDStart) < SkTo<int>(fUserDefinedCodeSnippets.size());
}
void ShaderCodeDictionary::dump(const Caps* caps, UniquePaintParamsID id) const {
    this->lookup(id).dump(caps, this, id);
}
#endif

SkSLType ShaderCodeDictionary::UniformTypeToSkSLType(const SkRuntimeEffect::Uniform& u) {
    return static_cast<SkSLType>(skia_rs_graphite_shaders_uniform_type_to_sksl_type(
            static_cast<int32_t>(u.type), static_cast<uint32_t>(u.flags)));
}

SkSpan<const Uniform> ShaderCodeDictionary::convertUniforms(const SkRuntimeEffect* e) {
    return ConvertRuntimeEffectUniforms(e->uniforms(), &fArena);
}

SkSpan<const Uniform> ShaderCodeDictionary::ConvertRuntimeEffectUniforms(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms, SkArenaAlloc* arena) {
    using rteU = SkRuntimeEffect::Uniform;
    const int n = uniforms.size();
    Uniform* arr = arena->makeInitializedArray<Uniform>(n, [&](int i) {
        const rteU& u = uniforms[i];
        const char* name = add_text_to_arena(u.name, arena);
        SkSLType ty = UniformTypeToSkSLType(u);
        return (u.flags & rteU::kArray_Flag) ? Uniform(name, ty, u.count) : Uniform(name, ty);
    });
    return SkSpan<const Uniform>(arr, n);
}

ShaderSnippet ShaderCodeDictionary::convertRuntimeEffect(const SkRuntimeEffect* e, const char* name) {
    auto flags = static_cast<SnippetRequirementFlags>(skia_rs_graphite_shaders_rte_requirement_flags(
            e->allowShader(), e->allowColorFilter(), e->allowBlender(),
            e->allowShader() ? all_sample_usages_are_passthrough(e) : false));
    int nChildren = SkTo<int>(e->children().size()) +
                    (SkRuntimeEffectPriv::UsesColorTransform(e) ? 2 : 0);
    return ShaderSnippet(name, nullptr, flags, this->convertUniforms(e), {},
                         GenerateRuntimeShaderPreamble, nChildren);
}

int ShaderCodeDictionary::findOrCreateRuntimeEffectSnippet(const SkRuntimeEffect* e) {
    SkAutoSpinlock lock{fSpinLock};
    if (int stableKey = SkRuntimeEffectPriv::StableKey(*e)) {
        if (IsSkiaKnownRuntimeEffect(stableKey)) {
            int idx = stableKey - kSkiaKnownRuntimeEffectsStart;
            if (!fKnownRuntimeEffectCodeSnippets[idx].fPreambleGenerator) {
                FfiShaderStrSlice s = skia_rs_graphite_shaders_known_rte_name(stableKey);
                const char* name = s.ptr
                        ? add_text_to_arena({reinterpret_cast<const char*>(s.ptr), s.len}, &fArena)
                        : "$Unknown";
                fKnownRuntimeEffectCodeSnippets[idx] = this->convertRuntimeEffect(e, name);
            }
            return stableKey;
        }
        if (IsViableUserDefinedKnownRuntimeEffect(stableKey)) {
            int idx = stableKey - kUserDefinedKnownRuntimeEffectsStart;
            return idx < fUserDefinedKnownCodeSnippets.size() ? stableKey : -1;
        }
        return -1;
    }

    RuntimeEffectKey key{static_cast<uint32_t>(SkRuntimeEffectPriv::Hash(*e)),
                         static_cast<uint32_t>(e->uniformSize())};
    if (int32_t* existing = fRuntimeEffectMap.find(key)) return *existing;
    fUserDefinedCodeSnippets.push_back(this->convertRuntimeEffect(
            e, SkRuntimeEffectPriv::HasName(*e) ? SkRuntimeEffectPriv::GetName(*e) : "RuntimeEffect"));
    int newID = kUnknownRuntimeEffectIDStart + fUserDefinedCodeSnippets.size() - 1;
    fRuntimeEffectMap.set(key, newID);
    return newID;
}

int ShaderCodeDictionary::findOrCreateMeshSnippet(const SkMeshSpecification* spec) {
    SkAutoSpinlock lock{fSpinLock};
    MeshSpecKey key{static_cast<uint32_t>(SkMeshSpecificationPriv::Hash(*spec)),
                    static_cast<uint32_t>(spec->stride()),
                    static_cast<uint32_t>(spec->uniformSize())};
    if (int32_t* existing = fMeshMap.find(key)) return *existing;
    fUserDefinedCodeSnippets.push_back(this->convertMeshShader(spec));
    int newID = kUnknownRuntimeEffectIDStart + fUserDefinedCodeSnippets.size() - 1;
    fMeshMap.set(key, newID);
    return newID;
}

ShaderSnippet ShaderCodeDictionary::convertMeshShader(const SkMeshSpecification* spec) {
    return ShaderSnippet("MeshShader", nullptr, SnippetRequirementFlags::kNone, {}, {},
                         NoopPreamble, SkTo<int>(spec->children().size()));
}

void ShaderCodeDictionary::registerUserDefinedKnownRuntimeEffects(
        SkSpan<sk_sp<SkRuntimeEffect>> effects) {
    SkAutoSpinlock lock{fSpinLock};
    for (const sk_sp<SkRuntimeEffect>& u : effects) {
        if (!u) continue;
        if (fUserDefinedKnownCodeSnippets.size() >= kUserDefinedKnownRuntimeEffectsReservedCnt) {
            SKIA_LOG_W("Too many user-defined known runtime effects. Only %d out of %zu will be known.\n",
                       kUserDefinedKnownRuntimeEffectsReservedCnt, effects.size());
            return;
        }
        RuntimeEffectKey key{static_cast<uint32_t>(SkRuntimeEffectPriv::Hash(*u)),
                             static_cast<uint32_t>(u->uniformSize())};
        if (fRuntimeEffectMap.find(key)) continue;
        fUserDefinedKnownCodeSnippets.push_back(this->convertRuntimeEffect(
                u.get(), SkRuntimeEffectPriv::HasName(*u) ? SkRuntimeEffectPriv::GetName(*u)
                                                          : "UserDefinedKnownRuntimeEffect"));
        int stableID = kUserDefinedKnownRuntimeEffectsStart + fUserDefinedKnownCodeSnippets.size() - 1;
        SkRuntimeEffectPriv::SetStableKey(u.get(), stableID);
        fUserDefinedKnownRuntimeEffects.push_back(u);
        fRuntimeEffectMap.set(key, stableID);
    }
    SkASSERT(fUserDefinedKnownCodeSnippets.size() == fUserDefinedKnownRuntimeEffects.size());
}

bool ShaderCodeDictionary::isUserDefinedKnownRuntimeEffect(int c) const {
    return IsViableUserDefinedKnownRuntimeEffect(c) &&
           (c - kUserDefinedKnownRuntimeEffectsStart) < fUserDefinedKnownCodeSnippets.size();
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
        Layout layout, SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : fLayout(layout) {
    fIDToPaintKey.push_back(PaintParamsKey::Invalid());
#if defined(SK_LEGACY_LINEAR_INSET)
    constexpr bool kLegacyInset = true;
#else
    constexpr bool kLegacyInset = false;
#endif
    static constexpr ShaderSnippet::GeneratePreambleForSnippetFn kPreambleFns[] = {
        nullptr, GenerateSolidColorPreamble, GenerateCoordManipulationPreamble,
        GenerateComposePreamble, GenerateRuntimeShaderPreamble, NoopPreamble,
    };
    static constexpr ShaderSnippet::GenerateLiftableExpressionFn kLiftFns[] = {
        nullptr, GenerateSolidColorExpression, GenerateLocalMatrixExpression,
        GenerateCoordNormalizeExpression,
    };

    const size_t count = skia_rs_graphite_shaders_builtin_count();
    SkASSERT(count == kBuiltInCodeSnippetIDCount);
    for (size_t i = 0; i < count; ++i) {
        RsBuiltinSnippetInfo info{};
        SkAssertResult(skia_rs_graphite_shaders_builtin_info(i, kLegacyInset, &info));
        const char* name = add_text_to_arena(
                {reinterpret_cast<const char*>(info.name), info.name_len}, &fArena);
        const char* staticFn = (info.static_fn && info.static_fn_len > 0)
                ? add_text_to_arena({reinterpret_cast<const char*>(info.static_fn), info.static_fn_len}, &fArena)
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
                        {reinterpret_cast<const char*>(ud.name), ud.name_len}, &fArena);
                auto ty = static_cast<SkSLType>(ud.sksl_type);
                uniforms.push_back(ud.count > 0 ? Uniform(uName, ty, ud.count) : Uniform(uName, ty));
            }
        }

        TArray<TextureAndSampler> samplers;
        samplers.reserve_exact(info.num_samplers);
        for (size_t sIdx = 0; sIdx < info.num_samplers; ++sIdx) {
            FfiShaderStrSlice s = skia_rs_graphite_shaders_builtin_sampler(i, sIdx);
            samplers.push_back(TextureAndSampler(
                    add_text_to_arena({reinterpret_cast<const char*>(s.ptr), s.len}, &fArena)));
        }

        fBuiltInCodeSnippets[i] = ShaderSnippet(
                name, staticFn, static_cast<SnippetRequirementFlags>(info.requirement_flags),
                SkSpan<const Uniform>(uniforms), SkSpan<const TextureAndSampler>(samplers),
                info.preamble_kind < std::size(kPreambleFns) ? kPreambleFns[info.preamble_kind] : nullptr,
                info.num_children,
                info.liftable_expr_kind < std::size(kLiftFns) ? kLiftFns[info.liftable_expr_kind] : nullptr,
                static_cast<ShaderSnippet::LiftableExpressionType>(info.liftable_expr_type),
                static_cast<Interpolation>(info.liftable_expr_interpolation));
    }

    for (int i = 0; i < kBuiltInCodeSnippetIDCount; ++i) {
        ShaderSnippet& s = fBuiltInCodeSnippets[i];
        SkASSERT(s.fName);
        if (s.fUniformStructName) {
            auto oc = UniformOffsetCalculator::ForStruct(fLayout);
            for (const Uniform& u : s.fUniforms) {
                SkASSERT(!u.isPaintColor());
                oc.advanceOffset(u.type(), u.count());
            }
            s.fRequiredAlignment = oc.requiredAlignment();
        }
    }
    this->registerUserDefinedKnownRuntimeEffects(userDefinedKnownRuntimeEffects);
}

// ============================================================================
// ShaderInfo
// ============================================================================

namespace {

struct LiftedExpression {
    raw_ptr<const ShaderNode> fNode;
    ShaderSnippet::Args fArgs;
    bool fEmitVarying = true;
};

static inline skgpu::BlendInfo lookup_blend_info(SkBlendMode mode) {
    RsBlendInfo b = skia_rs_graphite_shaders_blend_info_for_mode(static_cast<int32_t>(mode));
    return {static_cast<skgpu::BlendEquation>(b.equation),
            static_cast<skgpu::BlendCoeff>(b.src_coeff),
            static_cast<skgpu::BlendCoeff>(b.dst_coeff),
            SK_PMColor4fTRANSPARENT, b.writes_color};
}

static inline void pack_uniforms(SkSpan<const Uniform> uniforms, std::vector<RsUniformDesc>& out) {
    out.clear();
    out.reserve(uniforms.size());
    for (const Uniform& u : uniforms) {
        out.push_back({u8_ptr(u.name()), std::strlen(u.name()),
                       static_cast<int8_t>(u.type()), static_cast<int32_t>(u.count()),
                       u.isPaintColor()});
    }
}

std::string get_uniform_decls(UniformOffsetCalculator* offsetter, SkSpan<const Uniform> uniforms,
                              int suffix, bool* wrotePaintColor) {
    std::string result, uName;
    for (const Uniform& u : uniforms) {
        uName = u.name();
        if (u.isPaintColor() && wrotePaintColor) {
            if (*wrotePaintColor) {
#if defined(SK_DEBUG)
                SkSL::String::appendf(&result, "// deduplicated %s\n", u.name());
#endif
                continue;
            }
            *wrotePaintColor = true;
        } else if (suffix >= 0) {
            uName.append("_").append(std::to_string(suffix));
        }
        if (offsetter) {
            SkSL::String::appendf(&result, "layout(offset=%d) %s %s",
                                  offsetter->advanceOffset(u.type(), u.count()),
                                  SkSLTypeString(u.type()), uName.c_str());
        } else {
            SkSL::String::appendf(&result, "%s %s", SkSLTypeString(u.type()), uName.c_str());
        }
        if (u.count()) SkSL::String::appendf(&result, "[%d]", u.count());
        result.append(";\n");
    }
    return result;
}

std::string get_node_uniform_decls(UniformOffsetCalculator* offsetter, const ShaderNode* node,
                                   int* numUniforms, int* numUnlifted, bool* wrotePaintColor) {
    std::string result;
    SkSpan<const Uniform> uniforms = node->entry()->fUniforms;
    if (!uniforms.empty()) {
        *numUniforms += uniforms.size();
        if (!((node->requiredFlags() & SnippetRequirementFlags::kLiftExpression) ||
              (node->requiredFlags() & SnippetRequirementFlags::kOmitExpression))) {
            *numUnlifted += uniforms.size();
        }
        if (node->entry()->fUniformStructName) {
            if (offsetter) {
                auto sub = UniformOffsetCalculator::ForStruct(offsetter->layout());
                for (const Uniform& u : uniforms) sub.advanceOffset(u.type(), u.count());
                SkSL::String::appendf(&result, "layout(offset=%d) %s node_%d;",
                                      offsetter->advanceStruct(sub),
                                      node->entry()->fUniformStructName, node->keyIndex());
            } else {
                SkSL::String::appendf(&result, "%s node_%d;",
                                      node->entry()->fUniformStructName, node->keyIndex());
            }
        } else {
#if defined(SK_DEBUG)
            SkSL::String::appendf(&result, "// %d - %s uniforms\n",
                                  node->keyIndex(), node->entry()->fName);
#endif
            result += get_uniform_decls(offsetter, uniforms, node->keyIndex(), wrotePaintColor);
        }
    }
    for (const ShaderNode* c : node->children()) {
        result += get_node_uniform_decls(offsetter, c, numUniforms, numUnlifted, wrotePaintColor);
    }
    return result;
}

std::string emit_intrinsic_constants(const ResourceBindingRequirements& r) {
    RsBindingReqs reqs = to_rs_binding_reqs(r);
    std::string out;
    skia_rs_graphite_shaders_emit_intrinsic_constants(&reqs, &assign_std_string, &out);
    return out;
}

std::string emit_step_storage(const ResourceBindingRequirements& r, const RenderStep* step,
                              bool isSsbo) {
    if (!step || step->storageUniforms().empty()) return "";
    RsBindingReqs reqs = to_rs_binding_reqs(r);
    std::vector<RsUniformDesc> packed;
    pack_uniforms(step->storageUniforms(), packed);
    std::string out;
    skia_rs_graphite_shaders_emit_step_storage(
            &reqs, packed.data(), packed.size(), isSsbo, &assign_std_string, &out);
    return out;
}

std::string emit_uniforms_from_storage_buffer(const char* idxVar, SkSpan<const Uniform> uniforms) {
    std::vector<RsUniformDesc> packed;
    pack_uniforms(uniforms, packed);
    std::string out;
    skia_rs_graphite_shaders_emit_uniforms_from_ssbo(
            u8_ptr(idxVar), std::strlen(idxVar), packed.data(), packed.size(),
            &assign_std_string, &out);
    return out;
}

std::string get_node_texture_samplers(const ResourceBindingRequirements& r, const ShaderNode* node,
                                      int* binding, TArray<SamplerDesc>* outDescs) {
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
                        node->data().data(), node->data().size(), &push_sampler_desc_cb, outDescs);
            } else {
                outDescs->push_back_n(samplers.size());
            }
        }
        for (const TextureAndSampler& t : samplers) {
            result += EmitSamplerLayout(r, binding);
            SkSL::String::appendf(&result, " sampler2D %s_%d;\n", t.name(), node->keyIndex());
        }
    }
    for (const ShaderNode* c : node->children()) {
        result += get_node_texture_samplers(r, c, binding, outDescs);
    }
    return result;
}

SkSLType sksl_type_for_lifted_expression(ShaderSnippet::LiftableExpressionType t) {
    switch (t) {
        case ShaderSnippet::LiftableExpressionType::kLocalCoords:      return SkSLType::kFloat2;
        case ShaderSnippet::LiftableExpressionType::kPriorStageOutput: return SkSLType::kHalf4;
        default:                                                       return SkSLType::kVoid;
    }
}

std::string emit_varyings(const RenderStep* step, const char* direction, const RootNodesInfo& roots,
                          SkSpan<const LiftedExpression> lifted, bool emitSsboIdx, bool emitLocal) {
    std::string result;
    int loc = 0;
    auto appendVarying = [&](const Varying& v, const char* suffix = "") {
        const char* interp = v.interpolation() == Interpolation::kLinear ? "noperspective "
                           : v.interpolation() == Interpolation::kFlat   ? "flat " : "";
        SkSL::String::appendf(&result, "layout(location=%d) %s %s%s %s%s;\n",
                              loc++, direction, interp, SkSLTypeString(v.gpuType()),
                              v.name(), suffix);
    };
    if (emitSsboIdx) appendVarying({RenderStep::ssboIndexVarying(), SkSLType::kUInt});
    if (emitLocal) {
        appendVarying({"localCoordsVar",
                       step->usesFloat3LocalCoords() ? SkSLType::kFloat3 : SkSLType::kFloat2});
    }
    for (const LiftedExpression& e : lifted) {
        if (e.fEmitVarying) {
            const ShaderNode* n = e.fNode;
            std::string name = n->getExpressionVaryingName();
            appendVarying({name.c_str(),
                           sksl_type_for_lifted_expression(n->entry()->fLiftableExpressionType),
                           n->entry()->fLiftableExpressionInterpolation});
        }
    }
    for (const Varying& v : step->varyings()) appendVarying(v);
    if (roots.fMeshSpec) {
        for (const auto& v : SkMeshSpecificationPriv::Varyings(*roots.fMeshSpec)) {
            appendVarying({v.name.c_str(), SkMeshSpecificationPriv::VaryingTypeAsSLType(v.type)},
                          MeshRenderStep::kMeshVaryingMangleSuffix);
        }
    }
    return result;
}

void emit_preambles(const ShaderInfo& si, SkSpan<const ShaderNode*> nodes,
                    std::string treeLabel, std::string* preamble) {
    for (int i = 0; i < SkTo<int>(nodes.size()); ++i) {
        const ShaderNode* n = nodes[i];
        std::string next = treeLabel.empty() ? std::to_string(i)
                                             : (treeLabel + "<-" + std::to_string(i));
        if (n->numChildren() > 0) emit_preambles(si, n->children(), next, preamble);
        std::string p = n->entry()->fPreambleGenerator
                ? n->entry()->fPreambleGenerator(si, n) : n->generateDefaultPreamble(si);
        if (!p.empty()) {
#if defined(SK_DEBUG)
            SkSL::String::appendf(preamble, "// [%d]   %s: %s\n",
                                  n->keyIndex(), next.c_str(), n->entry()->fName);
#endif
            *preamble += p + "\n";
        }
    }
}

std::string emit_color_output(BlendFormula::OutputType ot, const char* outC, const char* inC) {
    std::string out;
    skia_rs_graphite_shaders_emit_color_output(
            static_cast<uint8_t>(ot), u8_ptr(outC), std::strlen(outC),
            u8_ptr(inC), std::strlen(inC), &assign_std_string, &out);
    return out;
}

void collect_lifted(SkSpan<const ShaderNode*> nodes, const ShaderSnippet::Args& args,
                    std::vector<LiftedExpression>& lifted) {
    for (const ShaderNode* n : nodes) {
        bool emitVar = SkToBool(n->requiredFlags() & SnippetRequirementFlags::kLiftExpression);
        bool emitVS = emitVar || (n->requiredFlags() & SnippetRequirementFlags::kOmitExpression);
        SkASSERT(!emitVS || n->entry()->fLiftableExpressionGenerator);
        ShaderSnippet::Args childArgs = args;
        if (emitVS && n->entry()->fLiftableExpressionGenerator) {
            lifted.push_back({n, args, emitVar});
            if (n->entry()->fLiftableExpressionType ==
                ShaderSnippet::LiftableExpressionType::kLocalCoords) {
                childArgs.fFragCoord = n->getExpressionVaryingName();
            } else {
                childArgs.fPriorStageOutput = n->getExpressionVaryingName();
            }
        }
        collect_lifted(n->children(), childArgs, lifted);
    }
}

}  // anonymous namespace

struct ShaderInfo::SharedGeneratorData {
    SK_ONLY_STACK_ALLOCATABLE;

    SharedGeneratorData(const Caps* caps, const ShaderCodeDictionary* dict,
                        const RuntimeEffectDictionary* rteDict, SkArenaAlloc* alloc,
                        const RenderStep* step, UniquePaintParamsID paintID,
                        const char* uniformSsboIndex)
            : fHasStepUniforms(step->numUniforms() > 0) {
        if (paintID.isValid()) {
            PaintParamsKey key = dict->lookup(paintID);
            SkASSERT(key.isValid());
            const int avail = caps->maxVaryings() - 2 - step->varyings().size();
            fRootsInfo = key.getRootNodes(caps, dict, rteDict, alloc, avail,
                                          !step->fragmentColorSkSLLocalCoordsVariable() &&
                                                  !step->usesFloat3LocalCoords());
            fNeedsLocalCoords = fRootsInfo.fSrcColor &&
                                SkToBool(fRootsInfo.fSrcColor->requiredFlags() &
                                         SnippetRequirementFlags::kLocalCoords);
        } else {
            fNeedsLocalCoords = false;
        }

        TArray<Uniform> allStepUniforms;
        for (const Uniform& u : step->uniforms()) allStepUniforms.push_back(u);
        if (fRootsInfo.fMeshSpec) {
            for (const Uniform& u : ShaderCodeDictionary::ConvertRuntimeEffectUniforms(
                         fRootsInfo.fMeshSpec->uniforms(), alloc)) {
                allStepUniforms.push_back(u);
            }
        }

        ShaderSnippet::Args liftArgs = ShaderSnippet::kDefaultArgs;
        liftArgs.fFragCoord = "stepLocalCoords";
        collect_lifted(fRootsInfo.fRoots, liftArgs, fLiftedExpr);
        bool vsHasLifted = false;
        for (const auto& e : fLiftedExpr) {
            if (!e.fNode->entry()->fUniforms.empty()) { vsHasLifted = true; break; }
        }

        fUseUniformStorageBufferVS = caps->storageBufferSupport() && (fHasStepUniforms || vsHasLifted);
        fUseUniformStorageBufferFS = caps->storageBufferSupport() && step->performsShading();
        bool useSSBO = fUseUniformStorageBufferVS || fUseUniformStorageBufferFS;

        int numPaintU = 0, numUnliftedU = 0;
        bool wrotePaintColor = false;
        const auto& br = caps->resourceBindingRequirements();
        auto offsetter = UniformOffsetCalculator::ForTopLevel(br.fUniformBufferLayout);
        UniformOffsetCalculator* offPtr = useSSBO ? nullptr : &offsetter;
        std::string fields;
        for (const ShaderNode* n : fRootsInfo.fRoots) {
            fields += get_node_uniform_decls(offPtr, n, &numPaintU, &numUnliftedU, &wrotePaintColor);
        }
        if (!allStepUniforms.empty()) {
            fields += get_uniform_decls(offPtr, allStepUniforms, -1, nullptr);
        }
        if (numPaintU > 0 || !allStepUniforms.empty()) {
            if (useSSBO) {
                fSharedPreamble = SkSL::String::printf(
                        "struct CombinedUniformData {%s};\n"
                        "layout (set=%d, binding=%d) readonly buffer CombinedUniforms {"
                        "CombinedUniformData combinedUniformData[];};\n",
                        fields.c_str(), br.fUniformsSetIdx, br.fCombinedUniformBufferBinding);
            } else {
                skia_rs_graphite_shaders_emit_uniform_header(
                        br.fUniformsSetIdx, br.fCombinedUniformBufferBinding,
                        &assign_std_string, &fSharedPreamble);
                fSharedPreamble += fields + "};\n\n";
            }
        }

        fHasPaintUniforms = numPaintU > 0;
        fHasLiftedPaintUniforms = (numPaintU - numUnliftedU) > 0;
        fHasSsboIndexVarying = useSSBO && (numUnliftedU > 0 ||
                (fHasStepUniforms && step->usesUniformsInFragmentSkSL()));
        if (useSSBO && uniformSsboIndex) {
            SkSL::String::appendf(&fSharedPreamble, "uint %s;\n", uniformSsboIndex);
        }
    }

    RootNodesInfo fRootsInfo;
    std::vector<LiftedExpression> fLiftedExpr;
    std::string fSharedPreamble;
    bool fNeedsLocalCoords, fHasSsboIndexVarying, fHasStepUniforms;
    bool fHasPaintUniforms, fHasLiftedPaintUniforms;
    bool fUseUniformStorageBufferVS, fUseUniformStorageBufferFS;
};

std::unique_ptr<ShaderInfo> ShaderInfo::Make(const Caps* caps, const ShaderCodeDictionary* dict,
                                             const RuntimeEffectDictionary* rteDict,
                                             const RenderPassDesc& rpDesc, const RenderStep* step,
                                             UniquePaintParamsID paintID,
                                             TArray<SamplerDesc>* outDescs) {
    const char* ssboIdx = (caps->storageBufferSupport() &&
                           (step->performsShading() || step->numUniforms() > 0))
            ? "uniformSsboIndex" : nullptr;
    const bool hasFS = paintID.isValid() && step->performsShading();
    auto result = std::unique_ptr<ShaderInfo>(new ShaderInfo(
            dict, rteDict, ssboIdx,
            hasFS ? rpDesc.fDstReadStrategy : DstReadStrategy::kNoneRequired));

    SkArenaAlloc alloc{256};
    SharedGeneratorData sd(caps, dict, rteDict, &alloc, step, paintID, result->uniformSsboIndex());
    result->fHasCombinedUniforms = sd.fHasStepUniforms || sd.fHasPaintUniforms;

    result->fAppendAttrs.reserve_exact(
            step->appendAttributes().size() +
            (sd.fRootsInfo.fMeshSpec ? sd.fRootsInfo.fMeshSpec->attributes().size() : 0));
    for (const Attribute& a : step->appendAttributes()) result->fAppendAttrs.push_back(a);
    if (sd.fRootsInfo.fMeshSpec) {
        for (const auto& a : sd.fRootsInfo.fMeshSpec->attributes()) {
            result->fAppendAttrs.push_back(Attribute::MakeFromSkMeshAttribute(a));
        }
    }

    SkString paintLabel = dict->idToString(caps, paintID);
    if (hasFS) {
        result->generateFragmentSkSL(caps, dict, paintLabel.c_str(), step, paintID,
                                     rpDesc.fColorAttachment.fFormat, rpDesc.fWriteSwizzle,
                                     outDescs, sd);
    } else {
        result->fBlendInfo.fWritesColor = false;
    }

    result->fStorageBufferStages |= step->storageBufferStages();
    FfiDepthSettings ds = skia_rs_graphite_shaders_compute_depth_settings(
            static_cast<uint8_t>(rpDesc.fDepthStencilAttachment.fFormat),
            step->requiresDepth(), step->performsShading());
    result->fDepthStencilSettings = {{static_cast<CompareOp>(ds.compare_op), ds.write_enabled},
                                     step->stencilSettings()};
    result->generateVertexSkSL(caps, step, sd);

    SkString rpLabel = rpDesc.toPipelineLabel();
    SkString swizStr = rpDesc.fWriteSwizzle.asString();
    LabelsOutCtx lctx{&result->fVSLabel, &result->fFSLabel, &result->fPipelineLabel};
    skia_rs_graphite_shaders_format_labels(
            u8_ptr(step->name()), std::strlen(step->name()),
            u8_ptr(paintLabel.c_str()), paintLabel.size(),
            u8_ptr(rpLabel.c_str()), rpLabel.size(),
            sd.fNeedsLocalCoords, u8_ptr(swizStr.c_str()), swizStr.size(),
            static_cast<uint8_t>(result->fDstReadStrategy),
            &set_vs_label_cb, &set_fs_label_cb, &set_pipe_label_cb, &lctx);
    return result;
}

ShaderInfo::ShaderInfo(const ShaderCodeDictionary* dict, const RuntimeEffectDictionary* rteDict,
                       const char* ssboIdx, DstReadStrategy dstRead)
        : fShaderCodeDictionary(dict), fRuntimeEffectDictionary(rteDict)
        , fUniformSsboIndex(ssboIdx), fDstReadStrategy(dstRead) {}

void ShaderInfo::generateFragmentSkSL(const Caps* caps, const ShaderCodeDictionary*,
                                      const char* label, const RenderStep* step,
                                      UniquePaintParamsID, TextureFormat targetFormat,
                                      Swizzle writeSwizzle, TArray<SamplerDesc>* outDescs,
                                      const SharedGeneratorData& sd) {
    SkASSERTF_RELEASE((sd.fRootsInfo.fRoots.size() >= 2 && sd.fRootsInfo.fRoots.size() <= 4) &&
                              sd.fRootsInfo.fSrcColor && sd.fRootsInfo.fFinalBlend,
                      "root node size = %zu, label = %s", sd.fRootsInfo.fRoots.size(), label);
    const ShaderNode* srcRoot = sd.fRootsInfo.fSrcColor;
    const ShaderNode* blendRoot = sd.fRootsInfo.fFinalBlend;
    const ShaderNode* clipRoot = sd.fRootsInfo.fClip;

    Coverage cov = step->coverage();
    if (cov == Coverage::kNone && clipRoot) cov = Coverage::kSingleChannel;

    const int32_t blendSnip = blendRoot->codeSnippetId();
    bool canHw = (blendSnip >= kFixedBlendIDOffset && blendSnip < kBuiltInCodeSnippetIDCount) &&
                 CanUseHardwareBlending(caps, targetFormat,
                                        static_cast<SkBlendMode>(blendSnip - kFixedBlendIDOffset), cov);
    FfiResolvedFinalBlend rb = skia_rs_graphite_shaders_resolve_final_blend(
            blendSnip, canHw, static_cast<uint8_t>(fDstReadStrategy));
    SkBlendMode finalBM = static_cast<SkBlendMode>(rb.blend_mode);
    fDstReadStrategy = static_cast<DstReadStrategy>(rb.dst_read);

    auto reqFlags = srcRoot->requiredFlags() | blendRoot->requiredFlags();
    if (clipRoot) reqFlags |= clipRoot->requiredFlags();

    const auto& br = caps->resourceBindingRequirements();
    std::string fsPreamble = emit_intrinsic_constants(br) +
                             emit_varyings(step, "in", sd.fRootsInfo, sd.fLiftedExpr,
                                           sd.fHasSsboIndexVarying, sd.fNeedsLocalCoords);

    if (fDstReadStrategy == DstReadStrategy::kReadFromInput) {
        SkSL::String::appendf(&fsPreamble,
                "layout (vulkan, input_attachment_index=0, set=%d, binding=0) "
                "subpassInput DstTextureInput;\n", br.fInputAttachmentSetIdx);
    }
    if (caps->storageBufferSupport() && (reqFlags & SnippetRequirementFlags::kStorageBuffer)) {
        SkSL::String::appendf(&fsPreamble,
                "layout (set=%d, binding=%d) readonly buffer FSStorageBuffer {\nfloat %s[];\n};\n",
                br.fUniformsSetIdx, br.fStorageBufferBinding, ShaderInfo::kStorageBufferName);
        fStorageBufferStages |= PipelineStageFlags::kFragmentShader;
    }
    if (step->fsUsesStorage() && step->numStorageUniforms() > 0) {
        fsPreamble += emit_step_storage(br, step, caps->storageBufferSupport());
        fStorageBufferStages |= PipelineStageFlags::kFragmentShader;
    }

    const bool useDstSampler = fDstReadStrategy == DstReadStrategy::kTextureCopy ||
                               fDstReadStrategy == DstReadStrategy::kTextureSample;
    int binding = 0;
    for (const ShaderNode* n : sd.fRootsInfo.fRoots) {
        fsPreamble += get_node_texture_samplers(br, n, &binding, outDescs);
    }
    if (step->hasTextures()) {
        int paintTex = binding;
        fsPreamble += step->texturesAndSamplersSkSL(br, &binding);
        if (outDescs) {
            outDescs->push_back_n(br.fSeparateTextureAndSamplerBinding
                                          ? (binding - paintTex) / 2 : binding - paintTex);
        }
    }
    if (useDstSampler) {
        fsPreamble += EmitSamplerLayout(br, &binding) + " sampler2D dstSampler;";
        if (outDescs) outDescs->push_back({});
    }
    fNumFragmentTexturesAndSamplers = binding;

    emit_preambles(*this, sd.fRootsInfo.fRoots, "", &fsPreamble);
    if (sd.fRootsInfo.fMeshShader) {
        fsPreamble += ShaderCodeDictionary::GenerateMeshFSPreamble(*this, sd.fRootsInfo.fMeshShader);
    }

    std::string mainBody = "void main() {";
    if (sd.fHasSsboIndexVarying) {
        SkSL::String::appendf(&mainBody, "%s = %s;\n",
                              this->uniformSsboIndex(), RenderStep::ssboIndexVarying());
    }
    if (srcRoot->requiredFlags() & SnippetRequirementFlags::kPrimitiveColor) {
        mainBody += "half4 primitiveColor;" + step->fragmentColorSkSL(sd.fRootsInfo);
    } else if (step->fragmentColorSkSLLocalCoordsVariable()) {
        mainBody += step->fragmentColorSkSL(sd.fRootsInfo);
    }

    ShaderSnippet::Args args = ShaderSnippet::kDefaultArgs;
    if (step->fragmentColorSkSLLocalCoordsVariable()) {
        args.fFragCoord = step->fragmentColorSkSLLocalCoordsVariable();
    } else if (sd.fNeedsLocalCoords && step->usesFloat3LocalCoords()) {
        mainBody += "float2 perspLocalCoords = localCoordsVar.xy / localCoordsVar.z;";
        args.fFragCoord = "perspLocalCoords";
    } else {
        args.fFragCoord = "localCoordsVar";
    }
    args.fPriorStageOutput = srcRoot->invokeAndAssign(*this, args, &mainBody);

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
            mainBody += "dstColor = sk_LastFragColor;";
        }
        args.fBlenderDstColor = "dstColor";
        args.fPriorStageOutput = blendRoot->invokeAndAssign(*this, args, &mainBody);
    }

    if (writeSwizzle != Swizzle::RGBA()) {
        SkSL::String::appendf(&mainBody, "%s = %s.%s;", args.fPriorStageOutput.c_str(),
                              args.fPriorStageOutput.c_str(), writeSwizzle.asString().c_str());
    }

    if (cov == Coverage::kNone) {
        fBlendInfo = lookup_blend_info(finalBM);
        SkSL::String::appendf(&mainBody, "sk_FragColor = %s;", args.fPriorStageOutput.c_str());
    } else {
        if (sd.fUseUniformStorageBufferFS && sd.fHasStepUniforms) {
            mainBody += emit_uniforms_from_storage_buffer(this->uniformSsboIndex(), step->uniforms());
        }
        mainBody += "half4 outputCoverage = half4(1);";
        if (step->coverage() != Coverage::kNone) mainBody += step->fragmentCoverageSkSL();
        if (clipRoot) {
            mainBody += "float2 devCoord = sk_FragCoord.xy - viewport.xy;";
            args.fFragCoord = "devCoord";
            std::string clipOut = clipRoot->invokeAndAssign(*this, args, &mainBody);
            SkSL::String::appendf(&mainBody, "outputCoverage *= %s.a;", clipOut.c_str());
        }
        const char* outC = args.fPriorStageOutput.c_str();
        if (fDstReadStrategy != DstReadStrategy::kNoneRequired) {
            if (useDstSampler) {
                mainBody += "if (all(lessThanEqual(outputCoverage.rgb, half3(0)))) {discard;}";
            }
            fBlendInfo = lookup_blend_info(finalBM);
            SkSL::String::appendf(&mainBody,
                    "sk_FragColor = %s * outputCoverage + dstColor * (1.0 - outputCoverage);", outC);
            if (cov == Coverage::kLCD) {
                SkSL::String::appendf(&mainBody,
                        "half3 lerpRGB = mix(dstColor.aaa, %s.aaa, outputCoverage.rgb);"
                        "sk_FragColor.a = max(max(lerpRGB.r, lerpRGB.g), lerpRGB.b);", outC);
            }
        } else if (finalBM > SkBlendMode::kLastCoeffMode) {
            fBlendInfo = lookup_blend_info(finalBM);
            mainBody += emit_color_output(BlendFormula::OutputType::kModulate_OutputType,
                                          "sk_FragColor", outC);
        } else {
            BlendFormula bf = (cov == Coverage::kLCD)
                    ? skgpu::GetLCDBlendFormula(finalBM)
                    : skgpu::GetBlendFormula(false, true, finalBM);
            fBlendInfo = {bf.equation(), bf.srcCoeff(), bf.dstCoeff(),
                          SK_PMColor4fTRANSPARENT, bf.modifiesDst()};
            if (cov == Coverage::kLCD) {
                mainBody += "outputCoverage.a = max(max(outputCoverage.r, outputCoverage.g), outputCoverage.b);";
            }
            mainBody += emit_color_output(bf.primaryOutput(), "sk_FragColor", outC);
            if (bf.hasSecondaryOutput()) {
                mainBody += emit_color_output(bf.secondaryOutput(), "sk_SecondaryFragColor", outC);
            }
        }
    }
    mainBody += "}\n";

    fFragmentSkSL.reserve(sd.fSharedPreamble.size() + fsPreamble.size() + mainBody.size() + 2);
    fFragmentSkSL = sd.fSharedPreamble + "\n" + fsPreamble + "\n" + mainBody;
}

void ShaderInfo::generateVertexSkSL(const Caps* caps, const RenderStep* step,
                                    const SharedGeneratorData& sd) {
    const auto& br = caps->resourceBindingRequirements();
    std::string vsPreamble = emit_intrinsic_constants(br) +
                             emit_varyings(step, "out", sd.fRootsInfo, sd.fLiftedExpr,
                                           sd.fHasSsboIndexVarying, sd.fNeedsLocalCoords);
    if (step->vsUsesStorage() && step->numStorageUniforms() > 0) {
        vsPreamble += emit_step_storage(br, step, caps->storageBufferSupport());
        fStorageBufferStages |= PipelineStageFlags::kVertexShader;
    }

    SkSpan<const Attribute> staticA = step->staticAttributes();
    SkSpan<const Attribute> appendA =
            this->appendAttributes().empty() ? step->appendAttributes() : this->appendAttributes();
    int attr = 0;
    auto addAttrs = [&](SkSpan<const Attribute> attrs, const char* dbgLabel) {
        if (attrs.empty()) return;
#if defined(SK_DEBUG)
        vsPreamble.append(dbgLabel);
#endif
        for (auto a : attrs) {
            SkSL::String::appendf(&vsPreamble, "layout(location=%d) in %s %s;\n",
                                  attr++, SkSLTypeString(a.gpuType()), a.name());
        }
    };
    addAttrs(staticA, "// static attrs\n");
    addAttrs(appendA, "// append attrs\n");
    if (sd.fRootsInfo.fMeshShader) {
        vsPreamble += ShaderCodeDictionary::GenerateMeshVSPreamble(*this, sd.fRootsInfo.fMeshShader);
    }

    const char* ctype = step->usesFloat3LocalCoords() ? "float3" : "float2";
    std::string mainBody = SkSL::String::printf(
            "void main() {%s stepLocalCoords = %s(0);", ctype, ctype);
    if (sd.fUseUniformStorageBufferVS) {
        SkSL::String::appendf(&mainBody, "%s = %s;\n",
                              this->uniformSsboIndex(), RenderStep::ssboIndexAttribute());
        if (sd.fHasStepUniforms) {
            mainBody += emit_uniforms_from_storage_buffer(this->uniformSsboIndex(), step->uniforms());
        }
    }
    mainBody += step->vertexSkSL(sd.fRootsInfo);
    mainBody += "sk_Position = float4(viewport.zw*devPosition.xy - sign(viewport.zw)*devPosition.ww,"
                "devPosition.zw);";
    if (sd.fNeedsLocalCoords) mainBody += "localCoordsVar = stepLocalCoords;";
    for (const LiftedExpression& e : sd.fLiftedExpr) {
        const ShaderNode* n = e.fNode;
        const char* ty = e.fEmitVarying ? "" : SkSLTypeString(
                sksl_type_for_lifted_expression(n->entry()->fLiftableExpressionType));
        SkSL::String::appendf(&mainBody, "%s %s = %s;", ty,
                              n->getExpressionVaryingName().c_str(),
                              n->entry()->fLiftableExpressionGenerator(*this, n, e.fArgs).c_str());
    }
    if (sd.fHasSsboIndexVarying) {
        SkSL::String::appendf(&mainBody, "%s = %s;", RenderStep::ssboIndexVarying(),
                              sd.fUseUniformStorageBufferVS ? this->uniformSsboIndex()
                                                            : RenderStep::ssboIndexAttribute());
    }
    mainBody += "}";

    fVertexSkSL.reserve(sd.fSharedPreamble.size() + vsPreamble.size() + mainBody.size() + 2);
    fVertexSkSL = sd.fSharedPreamble + "\n" + vsPreamble + "\n" + mainBody;
}

#if defined(GPU_TEST_UTILS)
std::string ShaderInfo::EmitStorageFallbackTexture(const ResourceBindingRequirements& r,
                                                   const RenderStep* step) {
    return emit_step_storage(r, step, /*isSsbo=*/false);
}
#endif

}  // namespace skgpu::graphite
