# Phase 3: SkSL Compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** Complete (`13/13` modules, `122/128` files — `117` ported + `5` offline `sksllex` pruned, `6` disabled/alternate deferred, of which `SkSLGraphiteModules.cpp` was subsequently ported in Phase 4B; cleaned up, tagged `phase3-pre-cleanup` / `phase3-complete`).

---

## Dependency Graph

Phase 3 covers all **128** files in `src/sksl/` (121) and `SkRuntime*` / `SkSLTypeShared` (7): **117** actively compiled in the baseline Linux build plus **11** disabled/offline-tool files (`5` offline `src/sksl/lex/*.cpp` lexer-generator tool files pruned during cleanup, `4` disabled HLSL/validator wrappers, `2` alternate module-loader files). **100% of all 117 active files have zero `third_party/` dependencies** and were rewritten in pure `#![forbid(unsafe_code)]` Rust.

```mermaid
flowchart TD
    P3_0["P3.0 SkSL Baseline (962 resources/sksl shaders x 6 backends) & GN Flags"]

    %% Layer 1: Frontend Core, Lexer, IR & Parser (Max 2 concurrent per wave)
    P3_0 --> P3_1["P3.1 skia-rs-sksl-core (17 files: Lexer, Types/Ops, Pool, Modules, SkSLTypeShared)"]
    P3_0 --> P3_2["P3.2 skia-rs-sksl-ir-types (23 files: Type, SymbolTable, Vars, Statements)"]

    P3_1 --> P3_3["P3.3 skia-rs-sksl-ir-expr (23 files: Exprs, Constructors, Swizzles, Functions)"]
    P3_2 --> P3_3

    P3_1 --> P3_4["P3.4 skia-rs-sksl-parser (4 files: Parser, ConstantFolder, Inliner, Compiler)"]
    P3_2 --> P3_4
    P3_3 --> P3_4

    %% Layer 2: Analysis, Transform Passes & Tracing
    P3_2 --> P3_5["P3.5 skia-rs-sksl-analysis (18 files: SkSLAnalysis + 17 analysis/* passes)"]
    P3_3 --> P3_5

    P3_4 --> P3_6["P3.6 skia-rs-sksl-transform (19 files: 16 transform/* + 3 tracing/* files)"]
    P3_5 --> P3_6

    %% Layer 3: Code Generators & RuntimeEffect
    P3_4 --> P3_7["P3.7 skia-rs-sksl-rp (2 files: RasterPipelineBuilder + RPCodeGenerator)"]
    P3_5 --> P3_7
    P3_6 --> P3_7

    P3_6 --> P3_8["P3.8 skia-rs-sksl-glsl (2 files: GLSLCodeGenerator + PipelineStageCodeGenerator)"]
    P3_6 --> P3_9["P3.9 skia-rs-sksl-metal (1 file: MetalCodeGenerator)"]
    P3_6 --> P3_10["P3.10 skia-rs-sksl-spirv (1 file: SPIRVCodeGenerator)"]
    P3_6 --> P3_11["P3.11 skia-rs-sksl-wgsl (1 file: WGSLCodeGenerator)"]

    P3_7 --> P3_12["P3.12 skia-rs-runtime-effect (6 files: SkRuntimeEffect/Shader/ColorFilter/ImageFilter/Blender, KnownEffects)"]
    P3_8 --> P3_12

    %% Convergence: Cleanup & Performance A/B
    P3_9 --> P3_DONE["Phase 3 Cleanup (phase3-pre-cleanup -> delete .cpp/toggles -> BENCHMARKS.md -> phase3-complete)"]
    P3_10 --> P3_DONE
    P3_11 --> P3_DONE
    P3_12 --> P3_DONE
```

---

## Module Porting Order & Status Tracker *(12 unique subagents + 1 coordinator = 13 logical agents, max 2 concurrent; 0 restarts)*

### Layer 0 — Differential Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.0 | `sksl-baseline` | `skia_rust_sksl_*` | Build a lightweight read-only SkSL differential driver (`tools/verify_sksl/sksl_dump.cpp` + `--phase3` / `--phase3-only` in `tools/verify_dm/`) that compiles all **962** shaders in `resources/sksl/` through `Compiler::convertProgram` (including `errors/` diagnostics & `/*#pragma settings*/` `ShaderCapsTestFactory`) and all 6 active backends (`glsl` 646, `metal` 646, `spirv` 646, `wgsl` 646, `skrp` 892, `stage` 304, plus `ir` 12 for mesh shaders = **3,792 rows**: `2,323` ok + `1,469` err) against read-only `skia-baseline/out/Original/libskia.a` into git-ignored `baselines/phase3-sksl/sksl_hashes.tsv`; verify `verify_dm --phase3` checks `1,000` GMs + `2,644` CPU tests (`~750+` `SkSL*`/`Runtime*` tests) + `7,032` Phase 2 image hashes + all `3,792` Phase 3 golden outputs; add 12 Phase 3 per-module toggles to `gn/skia_rust.gni` | Phase 2 | Solo | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 1 — Frontend Core, Lexer, IR & Parser (4 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (67 active files, ~21,078 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.1 | `skia-rs-sksl-core` | `skia_rust_sksl_core` | **17 files (100% pure Rust):** `SkSLLexer` (hand-written safe Rust lexer replacing the 2,103-line `sksllex` DFA), `SkSLOperator`, `SkSLBuiltinTypes`, `SkSLModule`, `SkSLModuleDataDefault`, `SkSLModuleLoader`, `SkSLPosition`, `SkSLString`, `SkSLUtil`, `SkSLOutputStream`, `SkSLPool`, `SkSLErrorReporter`, `SkSLContext`, `SkSLMangler`, `SkSLSampleUsage`, `SkSLIntrinsicList`, `src/core/SkSLTypeShared` | P3.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.2 | `skia-rs-sksl-ir-types` | `skia_rust_sksl_ir_types` | **23 files (100% pure Rust):** `src/sksl/ir/`: `SkSLType`, `SkSLSymbol`, `SkSLSymbolTable`, `SkSLVariable`, `SkSLVariableReference`, `SkSLVarDeclarations`, `SkSLTypeReference`, `SkSLStructDefinition`, `SkSLInterfaceBlock`, `SkSLLayout`, `SkSLModifierFlags`, `SkSLModifiersDeclaration`, `SkSLExtension`, `SkSLProgram`, `SkSLSetting`, `SkSLBlock`, `SkSLDoStatement`, `SkSLForStatement`, `SkSLIfStatement`, `SkSLSwitchCase`, `SkSLSwitchStatement`, `SkSLDiscardStatement`, `SkSLExpressionStatement` | P3.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.3 | `skia-rs-sksl-ir-expr` | `skia_rust_sksl_ir_expr` | **23 files (100% pure Rust):** `src/sksl/ir/`: `SkSLExpression`, `SkSLLiteral`, `SkSLBinaryExpression`, `SkSLPrefixExpression`, `SkSLPostfixExpression`, `SkSLTernaryExpression`, `SkSLFieldAccess`, `SkSLIndexExpression`, `SkSLSwizzle`, `SkSLChildCall`, `SkSLFunctionCall`, `SkSLFunctionDeclaration`, `SkSLFunctionDefinition`, `SkSLConstructor`, `SkSLConstructorArray`, `SkSLConstructorArrayCast`, `SkSLConstructorCompound`, `SkSLConstructorCompoundCast`, `SkSLConstructorDiagonalMatrix`, `SkSLConstructorMatrixResize`, `SkSLConstructorScalarCast`, `SkSLConstructorSplat`, `SkSLConstructorStruct` | P3.1, P3.2 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.4 | `skia-rs-sksl-parser` | `skia_rust_sksl_parser` | **4 files (100% pure Rust):** `SkSLParser` (recursive-descent parser), `SkSLConstantFolder`, `SkSLInliner`, `SkSLCompiler` | P3.1, P3.2, P3.3 | Wave C (pipelined w/ P3.6) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 2 — Analysis, Transform Passes & Debug Tracing (2 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (37 active files, ~5,723 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.5 | `skia-rs-sksl-analysis` | `skia_rust_sksl_analysis` | **18 files (100% pure Rust):** `SkSLAnalysis` + all 17 `src/sksl/analysis/*` passes (`CanExitWithoutReturningValue`, `CheckProgramStructure`, `CheckSymbolTableCorrectness`, `FinalizationChecks`, `GetLoopControlFlowInfo`, `GetLoopUnrollInfo`, `GetReturnComplexity`, `HasSideEffects`, `IsConstantExpression`, `IsDynamicallyUniformExpression`, `IsSameExpressionTree`, `IsTrivialExpression`, `ProgramUsage`, `ReturnsInputAlpha`, `Specialization`, `SwitchCaseContainsExit`, `SymbolTableStackBuilder`) | P3.1, P3.2 | Wave B (2-way w/ P3.3) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.6 | `skia-rs-sksl-transform` | `skia_rust_sksl_transform` | **19 files (100% pure Rust):** all 16 `src/sksl/transform/*` passes (`AddConstToVarModifiers`, `EliminateDead*`, `EliminateEmptyStatements`, `EliminateUnnecessaryBraces`, `EliminateUnreachableCode`, `FindAndDeclareBuiltin*`, `HoistSwitchVarDeclarationsAtTopLevel`, `RenamePrivateSymbols`, `ReplaceConstVarsWithLiterals`, `ReplaceSplatCastsWithSwizzles`, `RewriteIndexedSwizzle`, `Transform`) + all 3 `src/sksl/tracing/*` files (`SkSLDebugTracePlayer`, `SkSLDebugTracePriv`, `SkSLTraceHook`) | P3.4, P3.5 | Wave C (pipelined w/ P3.4) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 3 — Code Generators & `SkRuntimeEffect` (6 Subagents, 2-way Pipelined)
| # | Module / Crate | GN Flag | Key Skia Files Covered (13 active files, ~28,479 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.7 | `skia-rs-sksl-rp` | `skia_rust_sksl_rp` | **2 files (100% pure Rust):** `SkSLRasterPipelineBuilder` (3,909 lines) + `SkSLRasterPipelineCodeGenerator` (4,154 lines) — CPU bytecode emitter, slot allocator, register/branch/swizzle builder & `.skrp` dumper | P3.4, P3.5, P3.6 | Wave D (pipelined w/ P3.4, P3.8) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.8 | `skia-rs-sksl-glsl` | `skia_rust_sksl_glsl` | **2 files (100% pure Rust):** `SkSLGLSLCodeGenerator` (1,969 lines) + `SkSLPipelineStageCodeGenerator` (950 lines) | P3.6 | Wave E (pipelined w/ P3.7, P3.9) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.9 | `skia-rs-sksl-metal` | `skia_rust_sksl_metal` | **1 file (100% pure Rust):** `SkSLMetalCodeGenerator` (3,898 lines) | P3.6 | Wave E (pipelined w/ P3.8, P3.10) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.10 | `skia-rs-sksl-spirv` | `skia_rust_sksl_spirv` | **1 file (100% pure Rust):** `SkSLSPIRVCodeGenerator` (6,023 lines) — binary SPIR-V word emitter | P3.6 | Wave F (pipelined w/ P3.9, P3.11) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.11 | `skia-rs-sksl-wgsl` | `skia_rust_sksl_wgsl` | **1 file (100% pure Rust):** `SkSLWGSLCodeGenerator` (5,101 lines) | P3.6 | Wave F (pipelined w/ P3.10, P3.12) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.12 | `skia-rs-runtime-effect` | `skia_rust_runtime_effect` | **6 files (100% pure Rust):** `src/core/SkRuntimeEffect`, `src/core/SkKnownRuntimeEffects`, `src/core/SkRuntimeBlender`, `src/shaders/SkRuntimeShader`, `src/effects/colorfilters/SkRuntimeColorFilter`, `src/effects/imagefilters/SkRuntimeImageFilter` | P3.7, P3.8 | Wave G (pipelined w/ P3.11) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Disabled / Offline Files in `src/sksl/` (11 of 128 files)
- **5 offline lexer-generator files (`src/sksl/lex/{Main,NFA,RegexNode,RegexParser,TransitionTable}.cpp`):** Build-time C++ tool `sksllex` that generated `SkSLLexer.cpp` from `sksl.lex`; **pruned during Phase 3 cleanup** now that our hand-written safe Rust lexer unconditionally replaces `SkSLLexer.cpp` (along with the `sksllex` target in `BUILD.gn`).
- **4 optional backend/validator wrappers (`SkSLHLSLCodeGenerator.cpp`, `SkSLSPIRVtoHLSL.cpp`, `SkSLSPIRVValidator.cpp`, `SkSLWGSLValidator.cpp`, 241 lines total):** Thin wrappers around `third_party/{spirv-cross,spirv-tools,tint}` only compiled under Direct3D / debug-Vulkan / `skslc`; not compiled in Linux CPU baseline and left untouched until D3D/validator baselines are established.
- **2 alternate module-loader files (`SkSLGraphiteModules.cpp` [36 lines, ported in Phase 4B `P4.20`], `SkSLModuleDataFile.cpp` [30 lines, standalone `skslc`]):** Not compiled in CPU baseline.

### Phase 3 Architectural Notes
- **100% Pure Safe Rust (Zero `third_party/` dependencies):** Unlike Phase 2's codec bitstream boundary, all 117 active Phase 3 files are pure Skia code with zero `third_party/` library calls — every crate compiles under `#![forbid(unsafe_code)]` with zero external crates.io dependencies.
- **Why `P3.0` differential codegen verification matters:** `dm --src tests` compiles all 5 GPU codegen testbeds (`SkSL{GLSL,Metal,SPIRV,WGSL,PipelineStage}Testbed`), but each only compiles a 1-line shader (`sk_FragColor = half4(0)`). Running all `962` shaders from `resources/sksl/` through all 6 backends against `skia-baseline` in `P3.0` guaranteed 100% byte-for-byte codegen parity before Phase 4 GPU began.
- **Verification, Benchmarks & Cleanup (Complete):** All `13/13` modules passed `tools/verify_dm --phase3`, pre-cleanup state is tagged `phase3-pre-cleanup`, `122` Phase 3 `.cpp` files (`117` active + `5` offline `sksllex`) & toggles were removed, clean from-scratch rebuild (`2,725` targets) + full verification (`703/703` Rust tests, `2644/2644` CPU tests, `1000/1000` GMs, `7032/7032` Phase 2 image hashes, `3792/3792` Phase 3 SkSL hashes) passed, Phase 3 A/B results are logged in [`BENCHMARKS.md`](../BENCHMARKS.md), and completion is tagged `phase3-complete`.
