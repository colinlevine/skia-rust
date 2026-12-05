/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.7 C++/Rust FFI bridge (Part 2 of 2):
// Replaces src/sksl/codegen/SkSLRasterPipelineCodeGenerator.cpp.
// All RP slot allocation, LValue resolution, immutable deduplication, control-flow
// lowering, intrinsic lowering, debug trace emission, and instruction generation
// execute in `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-rp` (`codegen.rs`).

#include "src/sksl/codegen/SkSLRasterPipelineCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "src/core/SkTHash.h"
#include "src/core/SkUtils.h"
#include "src/rust_bridge/gen/skia_rs_sksl_rp.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLChildCall.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLContinueStatement.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <climits>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using SkiaRsDumpSlotDebugInfo = FfiDumpSlotDebugInfo;
using SkiaRsStringView = FfiStringView;
using SkiaRsIrFieldDesc = FfiIrFieldDesc;
using SkiaRsIrTypeDesc = FfiIrTypeDesc;
using SkiaRsIrVarDesc = FfiIrVarDesc;
using SkiaRsIrFuncDesc = FfiIrFuncDesc;
using SkiaRsIrSwitchCase = FfiIrSwitchCase;
using SkiaRsIrStmtDesc = FfiIrStmtDesc;
using SkiaRsIrExprDesc = FfiIrExprDesc;
using SkiaRsCodegenResult = FfiCodegenResult;

enum SkiaRsIrStmtTag : uint8_t {
    kStmtBlock = 0, kStmtBreak = 1, kStmtContinue = 2, kStmtDo = 3, kStmtExpression = 4,
    kStmtFor = 5, kStmtIf = 6, kStmtNop = 7, kStmtReturn = 8, kStmtSwitch = 9,
    kStmtVarDeclaration = 10, kStmtUnsupported = 11,
};

enum SkiaRsIrExprTag : uint8_t {
    kExprBinary = 0, kExprChildCall = 1, kExprConstructorCompound = 2, kExprConstructorCast = 3,
    kExprConstructorDiagonalMatrix = 4, kExprConstructorMatrixResize = 5, kExprConstructorSplat = 6,
    kExprEmpty = 7, kExprFieldAccess = 8, kExprFunctionCall = 9, kExprIndex = 10, kExprLiteral = 11,
    kExprPrefix = 12, kExprPostfix = 13, kExprSwizzle = 14, kExprTernary = 15,
    kExprVariableReference = 16, kExprUnsupported = 17,
};

struct IrDeleter {
    void operator()(void* p) const { skia_rs_sksl_rp_ir_free(p); }
};

class AstLowerer {
public:
    AstLowerer(const SkSL::Program& program,
               SkSL::DebugTracePriv* debugTrace,
               bool writeTraceOps)
            : fProgram(program)
            , fContext(program.fContext->fTypes, *program.fContext->fErrors)
            , fWriteTraceOps(debugTrace && writeTraceOps) {
        fContext.fConfig = program.fConfig.get();
        fContext.fModule = program.fContext->fModule;

        bool useRsqrt = false;
#if defined(SK_USE_RSQRT_IN_RP_NORMALIZE)
        useRsqrt = true;
#endif
        const std::string& src = *program.fSource;
        fIr.reset(skia_rs_sksl_rp_ir_new(
                reinterpret_cast<const uint8_t*>(src.data()),
                src.size(),
                debugTrace != nullptr,
                writeTraceOps,
                debugTrace ? debugTrace->fTraceCoord.fX : 0,
                debugTrace ? debugTrace->fTraceCoord.fY : 0,
                useRsqrt));
    }

    void* ir() const { return fIr.get(); }

    uint32_t lowerType(const SkSL::Type& rawType) {
        const SkSL::Type& type = rawType.resolve();
        if (uint32_t* found = fTypeMap.find(&type)) {
            return *found;
        }

        std::vector<SkiaRsIrFieldDesc> fields;
        std::vector<std::string_view> fieldNames;
        if (type.isStruct()) {
            SkSpan<const SkSL::Field> fspan = type.fields();
            fields.reserve(fspan.size());
            for (const SkSL::Field& f : fspan) {
                uint32_t ftype = this->lowerType(*f.fType);
                SkiaRsIrFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.type_id = ftype;
                fields.push_back(fd);
            }
        }

        std::string desc = type.description();
        SkiaRsIrTypeDesc td{};
        td.desc_ptr = reinterpret_cast<const uint8_t*>(desc.data());
        td.desc_len = desc.size();
        td.slot_count = type.slotCount();
        td.component_type_id = 0;
        td.columns = type.isArray() || type.isVector() || type.isMatrix() || type.isScalar()
                             ? type.columns()
                             : 1;
        td.rows = type.isVector() || type.isMatrix() || type.isScalar() ? type.rows() : 1;
        td.type_kind = static_cast<int8_t>(type.typeKind());
        td.number_kind = static_cast<int8_t>(type.numberKind());
        td.component_number_kind = static_cast<int8_t>(type.componentType().numberKind());

        uint32_t id = skia_rs_sksl_rp_ir_add_type(
                fIr.get(), &td, fields.data(), fields.size());
        fTypeMap.set(&type, id);

        const SkSL::Type& comp = type.componentType().resolve();
        uint32_t compId = (&comp == &type) ? id : this->lowerType(comp);
        skia_rs_sksl_rp_ir_set_type_component(fIr.get(), id, compId);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable& var) {
        if (uint32_t* found = fVarMap.find(&var)) {
            return *found;
        }
        uint32_t typeId = this->lowerType(var.type());
        SkSL::ProgramUsage::VariableCounts counts = fProgram.fUsage->get(var);
        std::string_view name = var.name();

        SkiaRsIrVarDesc vd{};
        vd.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        vd.name_len = name.size();
        vd.pos_start_offset = var.fPosition.valid() ? var.fPosition.startOffset() : 0;
        vd.type_id = typeId;
        vd.builtin = var.layout().fBuiltin;
        vd.read_count = counts.fRead;
        vd.write_count = counts.fWrite;
        vd.pos_valid = var.fPosition.valid();
        vd.is_uniform = var.modifierFlags().isUniform();
        SkSL::ModifierFlags inOut =
                var.modifierFlags() & (SkSL::ModifierFlag::kIn | SkSL::ModifierFlag::kOut);
        vd.is_out = (inOut == SkSL::ModifierFlag::kOut);
        vd.is_inout = (inOut == (SkSL::ModifierFlag::kIn | SkSL::ModifierFlag::kOut));

        uint32_t id = skia_rs_sksl_rp_ir_add_var(fIr.get(), &vd);
        fVarMap.set(&var, id);

        if (const SkSL::Expression* init = var.initialValue()) {
            uint32_t initId = this->lowerExpr(*init, /*cache=*/true, /*extractImmutables=*/false);
            skia_rs_sksl_rp_ir_set_var_initial_value(fIr.get(), id, initId);
        }
        return id;
    }

    uint32_t getCallSiteId(const SkSL::IRNode* node) {
        if (uint32_t* found = fCallSiteMap.find(node)) {
            return *found;
        }
        uint32_t id = fNextCallSiteId++;
        fCallSiteMap.set(node, id);
        return id;
    }

    uint32_t lowerFunction(const SkSL::FunctionDefinition& func) {
        if (uint32_t* found = fFuncMap.find(&func)) {
            return *found;
        }
        uint32_t id = skia_rs_sksl_rp_ir_reserve_func(fIr.get());
        fFuncMap.set(&func, id);

        const SkSL::FunctionDeclaration& decl = func.declaration();
        uint32_t retTypeId = this->lowerType(decl.returnType());

        const SkSL::Variable* coordsParam = decl.getMainCoordsParameter();
        const SkSL::Variable* inputColorParam = decl.getMainInputColorParameter();
        const SkSL::Variable* destColorParam = decl.getMainDestColorParameter();

        std::vector<uint32_t> paramIds;
        paramIds.reserve(decl.parameters().size());
        int32_t coordsId = -1;
        int32_t inputColorId = -1;
        int32_t destColorId = -1;
        for (const SkSL::Variable* p : decl.parameters()) {
            uint32_t pid = this->lowerVar(*p);
            paramIds.push_back(pid);
            if (p == coordsParam) {
                coordsId = static_cast<int32_t>(pid);
            }
            if (p == inputColorParam) {
                inputColorId = static_cast<int32_t>(pid);
            }
            if (p == destColorParam) {
                destColorId = static_cast<int32_t>(pid);
            }
        }

        uint32_t bodyId = this->lowerStmt(*func.body());
        std::string_view name = decl.name();
        std::string desc = decl.description();

        SkiaRsIrFuncDesc fd{};
        fd.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        fd.name_len = name.size();
        fd.desc_ptr = reinterpret_cast<const uint8_t*>(desc.data());
        fd.desc_len = desc.size();
        fd.pos_start_offset = decl.fPosition.valid() ? decl.fPosition.startOffset() : 0;
        fd.return_type_id = retTypeId;
        fd.main_coords_param = coordsId;
        fd.main_input_color_param = inputColorId;
        fd.main_dest_color_param = destColorId;
        fd.return_complexity = static_cast<int32_t>(SkSL::Analysis::GetReturnComplexity(func));
        fd.body_stmt_id = bodyId;
        fd.pos_valid = decl.fPosition.valid();
        fd.is_main = decl.isMain();

        skia_rs_sksl_rp_ir_set_func(fIr.get(), id, &fd, paramIds.data(), paramIds.size());
        return id;
    }

    void lowerGlobals() {
        for (const SkSL::ProgramElement* e : fProgram.elements()) {
            if (e->is<SkSL::GlobalVarDeclaration>()) {
                const SkSL::VarDeclaration& decl =
                        e->as<SkSL::GlobalVarDeclaration>().varDeclaration();
                uint32_t varId = this->lowerVar(*decl.var());
                int32_t valId = -1;
                int32_t constValId = -1;
                if (decl.value()) {
                    valId = static_cast<int32_t>(
                            this->lowerExpr(*decl.value(), true, false));
                    if (!fWriteTraceOps && fProgram.fUsage->get(*decl.var()).fWrite == 1) {
                        const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueForVariable(*decl.value());
                        if (cv) {
                            constValId = static_cast<int32_t>(
                                    this->lowerExpr(*cv, /*cache=*/false,
                                                    /*extractImmutables=*/true));
                        }
                    }
                }
                skia_rs_sksl_rp_ir_add_global(fIr.get(), varId, valId, constValId);
            }
        }
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsIrStmtDesc sd{};
        sd.pos_start_offset = s.fPosition.valid() ? s.fPosition.startOffset() : 0;
        sd.pos_valid = s.fPosition.valid();
        sd.i0 = -1;
        sd.i1 = -1;
        sd.i2 = -1;
        sd.i3 = -1;
        sd.i4 = 0;

        std::vector<uint32_t> children;
        std::vector<SkiaRsIrSwitchCase> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const SkSL::Block& b = s.as<SkSL::Block>();
                sd.tag = kStmtBlock;
                sd.i0 = static_cast<int32_t>(b.blockKind());
                children.reserve(b.children().size());
                for (const std::unique_ptr<SkSL::Statement>& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                sd.tag = kStmtBreak;
                break;
            case SkSL::Statement::Kind::kContinue:
                sd.tag = kStmtContinue;
                break;
            case SkSL::Statement::Kind::kDo: {
                const SkSL::DoStatement& d = s.as<SkSL::DoStatement>();
                sd.tag = kStmtDo;
                sd.i0 = static_cast<int32_t>(this->lowerStmt(*d.statement()));
                sd.i1 = static_cast<int32_t>(this->lowerExpr(*d.test(), true, false));
                sd.flag0 = SkSL::Analysis::GetLoopControlFlowInfo(*d.statement()).fHasContinue;
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const SkSL::ExpressionStatement& es = s.as<SkSL::ExpressionStatement>();
                sd.tag = kStmtExpression;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*es.expression(), true, false));
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const SkSL::ForStatement& f = s.as<SkSL::ForStatement>();
                sd.tag = kStmtFor;
                if (f.initializer()) {
                    sd.i0 = static_cast<int32_t>(this->lowerStmt(*f.initializer()));
                }
                if (f.test()) {
                    sd.i1 = static_cast<int32_t>(this->lowerExpr(*f.test(), true, false));
                }
                if (f.next()) {
                    sd.i2 = static_cast<int32_t>(this->lowerExpr(*f.next(), true, false));
                }
                sd.i3 = static_cast<int32_t>(this->lowerStmt(*f.statement()));
                if (f.unrollInfo()) {
                    sd.flag0 = true;
                    sd.i4 = f.unrollInfo()->fCount;
                }
                SkSL::Analysis::LoopControlFlowInfo info =
                        SkSL::Analysis::GetLoopControlFlowInfo(*f.statement());
                sd.flag1 = info.fHasContinue;
                sd.flag2 = info.fHasBreak;
                sd.flag3 = info.fHasReturn;
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const SkSL::IfStatement& i = s.as<SkSL::IfStatement>();
                sd.tag = kStmtIf;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*i.test(), true, false));
                sd.i1 = static_cast<int32_t>(this->lowerStmt(*i.ifTrue()));
                if (i.ifFalse()) {
                    sd.i2 = static_cast<int32_t>(this->lowerStmt(*i.ifFalse()));
                }
                break;
            }
            case SkSL::Statement::Kind::kNop:
                sd.tag = kStmtNop;
                break;
            case SkSL::Statement::Kind::kReturn: {
                const SkSL::ReturnStatement& r = s.as<SkSL::ReturnStatement>();
                sd.tag = kStmtReturn;
                if (r.expression()) {
                    sd.i0 = static_cast<int32_t>(this->lowerExpr(*r.expression(), true, false));
                }
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const SkSL::SwitchStatement& sw = s.as<SkSL::SwitchStatement>();
                sd.tag = kStmtSwitch;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*sw.value(), true, false));
                cases.reserve(sw.cases().size());
                for (const std::unique_ptr<SkSL::Statement>& stmt : sw.cases()) {
                    const SkSL::SwitchCase& sc = stmt->as<SkSL::SwitchCase>();
                    SkiaRsIrSwitchCase fc{};
                    fc.is_default = sc.isDefault();
                    fc.value = sc.isDefault() ? 0 : static_cast<int32_t>(sc.value());
                    fc.stmt_id = this->lowerStmt(*sc.statement());
                    cases.push_back(fc);
                }
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const SkSL::VarDeclaration& vd = s.as<SkSL::VarDeclaration>();
                sd.tag = kStmtVarDeclaration;
                sd.i0 = static_cast<int32_t>(this->lowerVar(*vd.var()));
                if (vd.value()) {
                    sd.i1 = static_cast<int32_t>(this->lowerExpr(*vd.value(), true, false));
                    if (!fWriteTraceOps && fProgram.fUsage->get(*vd.var()).fWrite == 1) {
                        const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueForVariable(*vd.value());
                        if (cv) {
                            sd.i2 = static_cast<int32_t>(
                                    this->lowerExpr(*cv, /*cache=*/false,
                                                    /*extractImmutables=*/true));
                        }
                    }
                }
                break;
            }
            default:
                sd.tag = kStmtUnsupported;
                break;
        }

        return skia_rs_sksl_rp_ir_add_stmt(fIr.get(),
                                          &sd,
                                          children.data(),
                                          children.size(),
                                          cases.data(),
                                          cases.size());
    }

    static bool extractImmutableValues(const SkSL::Expression& expr,
                                       std::vector<int32_t>* out) {
        if (!expr.supportsConstantValues()) {
            return false;
        }
        size_t numSlots = expr.type().slotCount();
        if (!SkTFitsIn<int>(numSlots)) {
            return false;
        }
        out->reserve(numSlots);
        for (size_t idx = 0; idx < numSlots; ++idx) {
            std::optional<double> v = expr.getConstantValue(idx);
            if (!v.has_value()) {
                return false;
            }
            double value = *v;
            switch (expr.type().slotType(idx).numberKind()) {
                case SkSL::Type::NumberKind::kFloat:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<float>(value)));
                    break;
                case SkSL::Type::NumberKind::kSigned:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<int32_t>(value)));
                    break;
                case SkSL::Type::NumberKind::kUnsigned:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<uint32_t>(value)));
                    break;
                case SkSL::Type::NumberKind::kBoolean:
                    out->push_back(value ? ~0 : 0);
                    break;
                default:
                    return false;
            }
        }
        return true;
    }

    uint32_t lowerExpr(const SkSL::Expression& e, bool cache, bool extractImmutables) {
        if (cache) {
            if (uint32_t* found = fExprMap.find(&e)) {
                return *found;
            }
        }

        uint32_t typeId = this->lowerType(e.type());
        SkiaRsIrExprDesc ed{};
        ed.pos_start_offset = e.fPosition.valid() ? e.fPosition.startOffset() : 0;
        ed.pos_valid = e.fPosition.valid();
        ed.type_id = typeId;
        ed.i0 = -1;
        ed.i1 = -1;
        ed.i2 = -1;

        double unusedConst = 0.0;
        ed.has_constant_value = SkSL::ConstantFolder::GetConstantValue(e, &unusedConst);
        ed.has_side_effects = SkSL::Analysis::HasSideEffects(e);
        ed.is_dynamically_uniform = SkSL::Analysis::IsDynamicallyUniformExpression(e);
        ed.is_trivial = SkSL::Analysis::IsTrivialExpression(e);

        std::vector<uint32_t> args;
        std::vector<int8_t> swizzle;
        std::vector<int32_t> immBits;
        std::string descStr;

        bool wantImmutables = extractImmutables;

        switch (e.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const SkSL::BinaryExpression& b = e.as<SkSL::BinaryExpression>();
                ed.tag = kExprBinary;
                ed.op_u8 = static_cast<uint8_t>(b.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*b.left(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*b.right(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kChildCall: {
                const SkSL::ChildCall& c = e.as<SkSL::ChildCall>();
                ed.tag = kExprChildCall;
                ed.i0 = static_cast<int32_t>(this->lowerVar(c.child()));
                args.reserve(c.arguments().size());
                for (const std::unique_ptr<SkSL::Expression>& a : c.arguments()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray:
            case SkSL::Expression::Kind::kConstructorArrayCast:
            case SkSL::Expression::Kind::kConstructorCompound:
            case SkSL::Expression::Kind::kConstructorStruct: {
                const SkSL::AnyConstructor& c = e.asAnyConstructor();
                ed.tag = kExprConstructorCompound;
                if (c.type().slotCount() > 1) {
                    wantImmutables = true;
                }
                args.reserve(c.argumentSpan().size());
                for (const std::unique_ptr<SkSL::Expression>& a : c.argumentSpan()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompoundCast:
            case SkSL::Expression::Kind::kConstructorScalarCast: {
                const SkSL::AnyConstructor& c = e.asAnyConstructor();
                ed.tag = kExprConstructorCast;
                ed.i0 = static_cast<int32_t>(
                        this->lowerExpr(*c.argumentSpan().front(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix: {
                const SkSL::ConstructorDiagonalMatrix& c =
                        e.as<SkSL::ConstructorDiagonalMatrix>();
                ed.tag = kExprConstructorDiagonalMatrix;
                wantImmutables = true;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorMatrixResize: {
                const SkSL::ConstructorMatrixResize& c = e.as<SkSL::ConstructorMatrixResize>();
                ed.tag = kExprConstructorMatrixResize;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorSplat: {
                const SkSL::ConstructorSplat& c = e.as<SkSL::ConstructorSplat>();
                ed.tag = kExprConstructorSplat;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kEmpty:
                ed.tag = kExprEmpty;
                break;
            case SkSL::Expression::Kind::kFieldAccess: {
                const SkSL::FieldAccess& fa = e.as<SkSL::FieldAccess>();
                ed.tag = kExprFieldAccess;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*fa.base(), cache, false));
                ed.i1 = fa.initialSlot();
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const SkSL::FunctionCall& fc = e.as<SkSL::FunctionCall>();
                ed.tag = kExprFunctionCall;
                ed.flag0 = fc.function().isIntrinsic();
                ed.intrinsic_i8 = static_cast<int8_t>(fc.function().intrinsicKind());
                ed.i1 = static_cast<int32_t>(this->getCallSiteId(&fc));
                if (!fc.function().isIntrinsic() && fc.function().definition()) {
                    ed.i0 = static_cast<int32_t>(
                            this->lowerFunction(*fc.function().definition()));
                }
                args.reserve(fc.arguments().size());
                for (const std::unique_ptr<SkSL::Expression>& a : fc.arguments()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const SkSL::IndexExpression& ix = e.as<SkSL::IndexExpression>();
                ed.tag = kExprIndex;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*ix.base(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*ix.index(), cache, false));
                SKSL_INT indexValue = 0;
                if (SkSL::ConstantFolder::GetConstantInt(*ix.index(), &indexValue)) {
                    ed.flag0 = true;
                    ed.const_index = indexValue;
                }
                if (std::unique_ptr<SkSL::Expression> rewritten =
                            SkSL::Transform::RewriteIndexedSwizzle(fContext, ix)) {
                    ed.i2 = static_cast<int32_t>(
                            this->lowerExpr(*rewritten, /*cache=*/false, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const SkSL::Literal& l = e.as<SkSL::Literal>();
                ed.tag = kExprLiteral;
                switch (l.type().numberKind()) {
                    case SkSL::Type::NumberKind::kFloat:
                        ed.i0 = sk_bit_cast<int32_t>(l.floatValue());
                        break;
                    case SkSL::Type::NumberKind::kSigned:
                        ed.i0 = static_cast<int32_t>(l.intValue());
                        break;
                    case SkSL::Type::NumberKind::kUnsigned:
                        ed.i0 = sk_bit_cast<int32_t>(static_cast<uint32_t>(l.intValue()));
                        break;
                    case SkSL::Type::NumberKind::kBoolean:
                        ed.i0 = l.boolValue() ? ~0 : 0;
                        break;
                    default:
                        ed.i0 = 0;
                        break;
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const SkSL::PrefixExpression& p = e.as<SkSL::PrefixExpression>();
                ed.tag = kExprPrefix;
                ed.op_u8 = static_cast<uint8_t>(p.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*p.operand(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const SkSL::PostfixExpression& p = e.as<SkSL::PostfixExpression>();
                ed.tag = kExprPostfix;
                ed.op_u8 = static_cast<uint8_t>(p.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*p.operand(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const SkSL::Swizzle& sw = e.as<SkSL::Swizzle>();
                ed.tag = kExprSwizzle;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*sw.base(), cache, false));
                swizzle.assign(sw.components().begin(), sw.components().end());
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const SkSL::TernaryExpression& t = e.as<SkSL::TernaryExpression>();
                ed.tag = kExprTernary;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*t.test(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*t.ifTrue(), cache, false));
                ed.i2 = static_cast<int32_t>(this->lowerExpr(*t.ifFalse(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const SkSL::VariableReference& vr = e.as<SkSL::VariableReference>();
                ed.tag = kExprVariableReference;
                ed.i0 = static_cast<int32_t>(this->lowerVar(*vr.variable()));
                if (vr.type().isScalar() || vr.type().isVector()) {
                    if (const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueOrNull(vr)) {
                        ed.i1 = static_cast<int32_t>(this->lowerExpr(*cv, true, false));
                    }
                }
                break;
            }
            default:
                ed.tag = kExprUnsupported;
                break;
        }

        if (wantImmutables) {
            if (extractImmutableValues(e, &immBits)) {
                ed.has_immutable_bits = true;
                descStr = e.description();
                ed.desc_ptr = reinterpret_cast<const uint8_t*>(descStr.data());
                ed.desc_len = descStr.size();
            }
        }

        uint32_t id = skia_rs_sksl_rp_ir_add_expr(fIr.get(),
                                                  &ed,
                                                  args.data(),
                                                  args.size(),
                                                  swizzle.data(),
                                                  swizzle.size(),
                                                  immBits.data(),
                                                  immBits.size());
        if (cache) {
            fExprMap.set(&e, id);
        }
        return id;
    }

private:
    const SkSL::Program& fProgram;
    SkSL::Context fContext;
    bool fWriteTraceOps = false;
    std::unique_ptr<void, IrDeleter> fIr;
    THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    THashMap<const SkSL::FunctionDefinition*, uint32_t> fFuncMap;
    THashMap<const SkSL::IRNode*, uint32_t> fCallSiteMap;
    THashMap<const SkSL::Expression*, uint32_t> fExprMap;
    uint32_t fNextCallSiteId = 0;
};

static void copySlotDebugInfos(std::vector<SkSL::SlotDebugInfo>* dst,
                               const SkiaRsDumpSlotDebugInfo* src,
                               size_t len) {
    dst->reserve(dst->size() + len);
    for (size_t i = 0; i < len; ++i) {
        const SkiaRsDumpSlotDebugInfo& s = src[i];
        SkSL::SlotDebugInfo info;
        info.name.assign(reinterpret_cast<const char*>(s.name_ptr), s.name_len);
        info.columns = s.columns;
        info.rows = s.rows;
        info.componentIndex = s.component_index;
        info.groupIndex = s.group_index;
        info.numberKind = static_cast<SkSL::Type::NumberKind>(s.number_kind);
        info.pos = s.pos_valid
                           ? SkSL::Position::Range(s.pos_start_offset, s.pos_start_offset)
                           : SkSL::Position{};
        info.fnReturnValue = s.fn_return_value;
        dst->push_back(std::move(info));
    }
}

}  // namespace

namespace SkSL {

std::unique_ptr<RP::Program> MakeRasterPipelineProgram(const SkSL::Program& program,
                                                       const FunctionDefinition& function,
                                                       DebugTracePriv* debugTrace,
                                                       bool writeTraceOps) {
    if (debugTrace) {
        debugTrace->setSource(*program.fSource);
    }

    AstLowerer lowerer(program, debugTrace, writeTraceOps);
    lowerer.lowerGlobals();
    uint32_t mainFuncId = lowerer.lowerFunction(function);
    uint32_t mainCallSiteId = lowerer.getCallSiteId(&function);
    skia_rs_sksl_rp_ir_set_main(lowerer.ir(), mainFuncId, mainCallSiteId);

    struct OutputCapture {
        DebugTracePriv* debugTrace;
        std::unique_ptr<RP::Program> program;
    };
    OutputCapture capture{debugTrace, nullptr};

    auto resultCb = [](void* rawCtx, const SkiaRsCodegenResult* res) {
        auto* cap = static_cast<OutputCapture*>(rawCtx);
        if (cap->debugTrace) {
            copySlotDebugInfos(&cap->debugTrace->fSlotInfo,
                               res->slot_info_ptr,
                               res->slot_info_len);
            copySlotDebugInfos(&cap->debugTrace->fUniformInfo,
                               res->uniform_info_ptr,
                               res->uniform_info_len);
            cap->debugTrace->fFuncInfo.reserve(cap->debugTrace->fFuncInfo.size() +
                                               res->func_names_len);
            for (size_t i = 0; i < res->func_names_len; ++i) {
                const SkiaRsStringView& sv = res->func_names_ptr[i];
                cap->debugTrace->fFuncInfo.push_back(FunctionDebugInfo{
                        std::string(reinterpret_cast<const char*>(sv.ptr), sv.len)});
            }
        }

        TArray<RP::Instruction> instrs;
        instrs.reserve_exact(SkToInt(res->instrs_len));
        for (size_t i = 0; i < res->instrs_len; ++i) {
            instrs.push_back(sk_bit_cast<RP::Instruction>(res->instrs_ptr[i]));
        }
        cap->program = std::make_unique<RP::Program>(std::move(instrs),
                                                     res->num_value_slots,
                                                     res->num_uniform_slots,
                                                     res->num_immutable_slots,
                                                     res->num_labels,
                                                     cap->debugTrace);
    };

    if (!skia_rs_sksl_rp_codegen_run(lowerer.ir(), resultCb, &capture)) {
        return nullptr;
    }
    return std::move(capture.program);
}

}  // namespace SkSL
