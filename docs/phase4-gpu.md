# Phase 4: GPU Backends — Ganesh (`4A`) & Graphite (`4B`) (`src/gpu/`, `src/text/gpu/`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** Complete (`29/29` modules: `4A` `18/18` + `4B` `11/11`; `463/463` Linux-active files → `27` safe Rust crates; `97` OS-specific/off-by-default deferred; cleaned up, tagged `phase4a-complete` / `phase4-complete`).

---

## Dependency Graph

Phase 4 covers all **560** GPU files (`546` in `src/gpu/` + `13` in `src/text/gpu/` + `1` deferred `src/sksl/SkSLGraphiteModules.cpp` from Phase 3): **463** Linux-active files across **all three Linux-possible GPU backends** (**Vulkan**, **OpenGL/EGL**, and **WebGPU/Dawn**) plus **97** platform-impossible (`Metal`, `Direct3D 12`, `Android`, non-EGL GL glue) and off-by-default experimental/wrapper files deferred to a later cross-platform/optional pass.

Phase 4 was executed in two milestone checkpoints so **4A (Ganesh)** stayed fast and clean before enabling Dawn's CMake build in **4B (Graphite)**:
- **Sub-Phase 4A (`314` active files → `17` safe Rust crates):** Shared GPU + GPU Text + Shared Vulkan + Ganesh Core + Ganesh Vulkan + Ganesh OpenGL/EGL → `phase4a-pre-cleanup` → `phase4a-complete`.
- **Sub-Phase 4B (`149` active files → `10` safe Rust crates):** Graphite Core + Precompile + Graphite Vulkan + Graphite Dawn → `phase4-pre-cleanup` → `phase4-complete`.

```mermaid
flowchart TD
    P4_0["P4.0a 4A GPU Baseline (Lavapipe vk + Mesa EGL gl/gles + mock) & GN Flags"]

    %% Sub-Phase 4A: Shared GPU, Text & Ganesh + Vulkan + OpenGL/EGL (314 files, 17 crates)
    P4_0 --> P4_1["P4.1 skia-rs-gpu-shared (18 files: src/gpu + tessellate)"]
    P4_0 --> P4_2["P4.2 skia-rs-gpu-text (13 files: src/text/gpu Slug/SubRun)"]
    P4_1 --> P4_3["P4.3 skia-rs-gpu-vk-shared (7 files: src/gpu/vk + VMA)"]

    P4_1 --> P4_4["P4.4 skia-rs-ganesh-geom (13 files: geometry + tessellate)"]
    P4_1 --> P4_5["P4.5 skia-rs-ganesh-core (26 files: Caps, Types, Mock)"]
    P4_5 --> P4_6["P4.6 skia-rs-ganesh-resources (28 files: Gpu, Cache, Proxies)"]

    P4_6 --> P4_7["P4.7 skia-rs-ganesh-glsl (24 files: GLSL Builder, Processors, Pipeline)"]
    P4_7 --> P4_8["P4.8 skia-rs-ganesh-effects (22 files: effects/* + gradients/*)"]

    P4_4 --> P4_9["P4.9 skia-rs-ganesh-ops-draw (19 files: Draw/Rect/Oval/Texture Ops)"]
    P4_8 --> P4_9
    P4_4 --> P4_10["P4.10 skia-rs-ganesh-ops-path (22 files: PathRenderers & Tess Ops)"]
    P4_8 --> P4_10
    P4_2 --> P4_11["P4.11 skia-rs-ganesh-atlas-text (8 files: Atlas, TextStrike, AtlasTextOp)"]
    P4_6 --> P4_11

    P4_9 --> P4_12["P4.12 skia-rs-ganesh-tasks (25 files: RenderTasks, Contexts, DDL)"]
    P4_10 --> P4_12
    P4_11 --> P4_13["P4.13 skia-rs-ganesh-surface (23 files: SurfaceContext, Device, Images)"]
    P4_12 --> P4_13

    P4_3 --> P4_14["P4.14 skia-rs-ganesh-vk-core (19 files: VkCaps, Images, Descriptors)"]
    P4_13 --> P4_14
    P4_14 --> P4_15["P4.15 skia-rs-ganesh-vk-gpu (15 files: VkCmdBuf, Pipelines, GrVkGpu)"]

    P4_13 --> P4_16["P4.16 skia-rs-ganesh-gl-core (15 files: GLCaps, Assemble, EGL Interface)"]
    P4_16 --> P4_17["P4.17 skia-rs-ganesh-gl-gpu (17 files: GLGpu, GLProgramBuilder, GLPasses)"]

    P4_15 --> P4A_DONE["Checkpoint 4A Cleanup (phase4a-pre-cleanup -> delete 314 .cpp -> BENCHMARKS.md -> phase4a-complete)"]
    P4_17 --> P4A_DONE

    %% Sub-Phase 4B: Graphite + Vulkan + Dawn (149 files, 10 crates)
    P4A_DONE --> P4_0B["P4.0b 4B GPU Baseline (Lavapipe grvk + grdawn_vk) & Graphite GN Flags"]
    P4_0B --> P4_18["P4.18 skia-rs-graphite-geom (11 files: geom, layout, buffer)"]
    P4_0B --> P4_19["P4.19 skia-rs-graphite-core (19 files: Caps, Formats, Resources, Caches)"]

    P4_18 --> P4_20["P4.20 skia-rs-graphite-shaders (12 files: ShaderDict, PaintParams, SkSLGraphiteModules)"]
    P4_19 --> P4_20
    P4_20 --> P4_21["P4.21 skia-rs-graphite-precompile (10 files: PrecompileContext + precompile/*)"]

    P4_18 --> P4_22["P4.22 skia-rs-graphite-render (18 files: Renderer + 16 RenderSteps)"]
    P4_20 --> P4_22
    P4_22 --> P4_23["P4.23 skia-rs-graphite-tasks (19 files: draw/*, task/*, compute/*, Queue)"]
    P4_21 --> P4_24["P4.24 skia-rs-graphite-device (23 files: Context, Recorder, Device, Atlas, Text, Images)"]
    P4_23 --> P4_24

    P4_24 --> P4_25["P4.25 skia-rs-graphite-vk-core (13 files: VulkanCaps, Buffers, Textures, RenderPass)"]
    P4_25 --> P4_26["P4.26 skia-rs-graphite-vk-exec (9 files: VulkanCmdBuf, Pipelines, SPIR-V, Queue)"]
    P4_24 --> P4_27["P4.27 skia-rs-graphite-dawn (15 files: DawnCaps, CmdBuf, Pipelines, Queue)"]

    P4_26 --> P4B_DONE["Phase 4 Final Cleanup (phase4-pre-cleanup -> delete 149 .cpp -> BENCHMARKS.md -> phase4-complete)"]
    P4_27 --> P4B_DONE
```

---

## Module Porting Order & Status Tracker *(Complete — max 2 concurrent subagents per wave; tagged `phase4-complete`)*

### Prerequisites (One-Time Linux Host Setup)
- **Vulkan (Lavapipe):** Already installed (`libvulkan.so.1`, `lvp_icd.x86_64.json`, bundled `third_party/externals/{vulkan-headers,vulkanmemoryallocator}`).
- **OpenGL/EGL (`4A`):** `sudo apt install libegl-dev libgles-dev` (`libegl-dev` provides `EGL/egl.h` + `libEGL.so`; `libgles-dev` provides `GLES2/gl2.h`; runtime Mesa EGL 1.5 `OpenGL` + `OpenGL_ES` with `LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless` verified working headless).
- **WebGPU/Dawn (`4B`):** `sudo apt install cmake libx11-xcb-dev` (required for `third_party/dawn/build_dawn.py` and Dawn's Linux X11/XCB headers in `xlib_with_undefs.h`) plus Ninja ≥ 1.11 on `PATH` (prepend `third_party/ninja` `1.12.1` ahead of Ubuntu 22.04's `1.10.1`, which lacks `-t inputs`).

### Sub-Phase 4A — Shared GPU, GPU Text, Ganesh Core, Ganesh Vulkan & Ganesh OpenGL/EGL (`314` active files → `17` crates)

#### Layer 0A — Ganesh GPU Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.0a | `ganesh-baseline` | `skia_rust_gpu_*`, `skia_rust_ganesh_*` | Build read-only `skia-baseline` in `/tmp` symlink tree with `skia_enable_ganesh = true skia_use_vulkan = true skia_use_gl = true skia_use_egl = true skia_enable_graphite = false`; run `dm` twice on headless Mesa Lavapipe (`--config vk`), headless Mesa EGL (`--config gl gles`), and `--config mock` to produce deterministic baselines in git-ignored `baselines/phase4-gpu/` & log counts/skiplist in `BASELINE.toml`; extend `tools/verify_dm` with `--phase4a`; enable `skia_use_vulkan = true skia_use_gl = true skia_use_egl = true` in `skia-rewrite/out/Rust/args.gn` and verify 100% baseline parity; add 17 Phase 4A toggles to `gn/skia_rust.gni` | Phase 3, `libegl-dev`, `libgles-dev` | Solo | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: vk 1067/1067, gl 1068/1068, gles 1067/1067, mock 1043/1043, GPU tests 685/685`) |

#### Layer 1 — Shared GPU, GPU Text & Shared Vulkan (`38` active files, `~11,058` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.1 | `skia-rs-gpu-shared` | `skia_rust_gpu_shared` | **18 files (`2,928` lines, 100% pure Rust):** All `16` `src/gpu/*.cpp` (`Blend`, `BlendFormula`, `BlurUtils`, `DataUtils`, `DitherUtils`, `GlobalResourceStats`, `GradientBitmap`, `MutableTextureState`, `RectanizerPow2`, `RectanizerSkyline`, `ResourceKey`, `ShaderErrorHandler`, `SkBackingFit`, `SkSLToBackend`, `Swizzle`, `TiledTextureUtils`) + both `2` `src/gpu/tessellate/*.cpp` (`FixedCountBufferUtils`, `Tessellation`) | P4.0a | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `35/35` Rust tests) |
| P4.2 | `skia-rs-gpu-text` | `skia_rust_gpu_text` | **13 files (`4,372` lines, 100% pure Rust):** All `13` `src/text/gpu/*.cpp` (`DistanceFieldAdjustTable`, `GlyphVector`, `SDFMaskFilter`, `SkChromeRemoteGlyphCache`, `Slug`, `SlugImpl`, `StrikeCache`, `SubRunAllocator`, `SubRunContainer`, `SubRunControl`, `TextBlob`, `TextBlobRedrawCoordinator`, `VertexFiller`) | P4.0a | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `43/43` Rust tests) |
| P4.3 | `skia-rs-gpu-vk-shared` | `skia_rust_gpu_vk_shared` | **7 files (`3,758` lines):** `src/gpu/vk/`: `VulkanExtensions`, `VulkanInterface`, `VulkanMemory`, `VulkanMutableTextureState`, `VulkanPreferredFeatures`, `VulkanUtilsPriv` + `vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp` *(Vulkan C API dispatch & third-party VMA wrapper behind thin FFI)* | P4.1 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `29/29` Rust tests) |

#### Layer 2 — Ganesh Geometry, Core Types, Mock & Resources (`67` active files, `~23,055` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.4 | `skia-rs-ganesh-geom` | `skia_rust_ganesh_geom` | **13 files (`8,718` lines, 100% pure Rust):** All `8` `ganesh/geometry/*.cpp` (`GrAAConvexTessellator`, `GrAATriangulator`, `GrPathUtils`, `GrQuad`, `GrQuadUtils`, `GrShape`, `GrStyledShape`, `GrTriangulator`) + all `5` `ganesh/tessellate/*.cpp` (`GrPathTessellationShader`, `GrStrokeTessellationShader`, `GrTessellationShader`, `PathTessellator`, `StrokeTessellator`) | P4.1 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `26/26` Rust tests) |
| P4.5 | `skia-rs-ganesh-core` | `skia_rust_ganesh_core` | **26 files (`5,928` lines, 100% pure Rust):** `GrCaps`, `GrShaderCaps`, `GrDriverBugWorkarounds`, `GrColorInfo`, `GrColorSpaceXform`, `GrImageInfo`, `GrDataUtils`, `GrStyle`, `GrStencilSettings`, `GrUtil`, `GrBackendUtils`, `GrBackendSurface`, `GrBackendSemaphore`, `GrYUVABackendTextures`, `GrSurfaceCharacterization`, `GrShaderVar`, `GrMemoryPool`, `GrAuditTrail`, `GrPersistentCacheUtils`, `GrTestUtils`, `GrDistanceFieldGenFromVector`, `SkGr` + all `4` `ganesh/mock/*.cpp` | P4.1 | Wave C (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `37/37` Rust tests) |
| P4.6 | `skia-rs-ganesh-resources` | `skia_rust_ganesh_resources` | **28 files (`8,409` lines, 100% pure Rust):** `GrGpu`, `GrGpuResource`, `GrManagedResource`, `GrAttachment`, `GrSurface`, `GrTexture`, `GrRenderTarget`, `GrGpuBuffer`, `GrBufferAllocPool`, `GrRingBuffer`, `GrStagingBufferManager`, `GrClientMappedBufferManager`, `GrEagerVertexAllocator`, `GrMeshBuffers`, `GrVertexChunkArray`, `GrResourceCache`, `GrResourceProvider`, `GrResourceAllocator`, `GrThreadSafeCache`, `GrThreadSafePipelineBuilder`, `GrSurfaceProxy`, `GrTextureProxy`, `GrTextureProxyCacheAccess`, `GrRenderTargetProxy`, `GrTextureRenderTargetProxy`, `GrSurfaceProxyView`, `GrYUVATextureProxies`, `GrProxyProvider` | P4.5 | Wave C/D | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `29/29` Rust tests) |

#### Layer 3 — Ganesh GLSL Builder, Processors, Effects & Gradients (`46` active files, `~14,901` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.7 | `skia-rs-ganesh-glsl` | `skia_rust_ganesh_glsl` | **24 files (`6,340` lines, 100% pure Rust):** All `8` `ganesh/glsl/*.cpp` + `GrSPIRVUniformHandler`, `GrSPIRVVaryingHandler`, `GrUniformDataManager`, `GrProcessor`, `GrProcessorAnalysis`, `GrProcessorSet`, `GrProcessorUnitTest`, `GrProgramDesc`, `GrProgramInfo`, `GrPipeline`, `GrPaint`, `GrGeometryProcessor`, `GrDefaultGeoProcFactory`, `GrXferProcessor`, `GrFragmentProcessor`, `GrFragmentProcessors` | P4.6 | Wave D (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `38/38` Rust tests) |
| P4.8 | `skia-rs-ganesh-effects` | `skia_rust_ganesh_effects` | **22 files (`8,561` lines, 100% pure Rust):** All `20` `ganesh/effects/*.cpp` (`GrBezierEffect`, `GrBicubicEffect`, `GrBitmapTextGeoProc`, `GrBlendFragmentProcessor`, `GrColorTableEffect`, `GrConvexPolyEffect`, `GrCoverageSetOpXP`, `GrCustomXfermode`, `GrDisableColorXP`, `GrDistanceFieldGeoProc`, `GrMatrixEffect`, `GrModulateAtlasCoverageEffect`, `GrOvalEffect`, `GrPerlinNoise2Effect`, `GrPorterDuffXferProcessor`, `GrRRectEffect`, `GrShadowGeoProc`, `GrSkSLFP`, `GrTextureEffect`, `GrYUVtoRGBEffect`) + both `2` `ganesh/gradients/*.cpp` | P4.7 | Wave E (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `27/27` Rust tests) |

#### Layer 4 — Ganesh Ops, Path Renderers, Atlas & Text (`49` active files, `~27,549` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.9 | `skia-rs-ganesh-ops-draw` | `skia_rust_ganesh_ops_draw` | **19 files (`15,753` lines, 100% pure Rust):** `GrOp`, `GrMeshDrawOp`, `GrSimpleMeshDrawOpHelper`, `GrSimpleMeshDrawOpHelperWithStencil`, `ClearOp`, `FillRectOp`, `FillRRectOp`, `StrokeRectOp`, `QuadPerEdgeAA`, `GrOvalOpFactory`, `ShadowRRectOp`, `TextureOp`, `LatticeOp`, `RegionOp`, `DrawAtlasOp`, `DrawMeshOp`, `DrawableOp`, `DashOp`, `OpsTask` | P4.4, P4.8 | Wave F (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `34/34` Rust tests) |
| P4.10 | `skia-rs-ganesh-ops-path` | `skia_rust_ganesh_ops_path` | **22 files (`9,131` lines, 100% pure Rust):** `PathRenderer`, `PathRendererChain`, `GrDrawOpTest`, `AAConvexPathRenderer`, `AAHairLinePathRenderer`, `AALinearizingConvexPathRenderer`, `AtlasInstancedHelper`, `AtlasPathRenderer`, `AtlasRenderTask`, `DashLinePathRenderer`, `DefaultPathRenderer`, `DrawAtlasPathOp`, `PathInnerTriangulateOp`, `PathStencilCoverOp`, `PathTessellateOp`, `SmallPathAtlasMgr`, `SmallPathRenderer`, `SmallPathShapeData`, `SoftwarePathRenderer`, `StrokeTessellateOp`, `TessellationPathRenderer`, `TriangulatingPathRenderer` | P4.4, P4.8 | Wave F (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `42/42` Rust tests) |
| P4.11 | `skia-rs-ganesh-atlas-text` | `skia_rust_ganesh_atlas_text` | **8 files (`2,665` lines, 100% pure Rust):** `GrAtlasTypes`, `GrDrawOpAtlas`, `GrDynamicAtlas`, `GrSWMaskHelper`, `AtlasTextOp` + all `3` `ganesh/text/*.cpp` (`GlyphData`, `GrAtlasManager`, `TextStrike`) | P4.2, P4.6 | Wave E (2-way w/ P4.8) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `26/26` Rust tests) |

#### Layer 5 — Ganesh Tasks, Contexts, SurfaceContext, Device & Images (`48` active files, `~21,337` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.12 | `skia-rs-ganesh-tasks` | `skia_rust_ganesh_tasks` | **25 files (`6,039` lines, 100% pure Rust):** `GrRenderTask`, `GrRenderTaskCluster`, `GrBufferTransferRenderTask`, `GrBufferUpdateRenderTask`, `GrCopyRenderTask`, `GrTextureResolveRenderTask`, `GrTransferFromRenderTask`, `GrWaitRenderTask`, `GrWritePixelsRenderTask`, `GrOpsRenderPass`, `GrOpFlushState`, `GrOnFlushResourceProvider`, `GrMeshDrawTarget`, `GrDrawingManager`, `GrContext_Base`, `GrContextThreadSafeProxy`, `GrImageContext`, `GrRecordingContext`, `GrRecordingContextPriv`, `GrDirectContext`, `GrDirectContextPriv`, `GrDDLContext`, `GrDDLTask`, `GrDeferredDisplayList`, `GrDeferredDisplayListRecorder` | P4.9, P4.10 | Wave G (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `38/38` Rust tests) |
| P4.13 | `skia-rs-ganesh-surface` | `skia_rust_ganesh_surface` | **23 files (`15,298` lines, 100% pure Rust):** `SurfaceContext`, `SurfaceFillContext`, `SurfaceDrawContext`, `ClipStack`, `GrFixedClip`, `StencilMaskHelper`, `GrBlurUtils`, `Device`, `Device_drawTexture`, `GrCanvas`, `GrBackendTextureImageGenerator`, `GrPromiseImageTexture` + all `10` active `ganesh/image/*.cpp` + `ganesh/surface/SkSurface_Ganesh.cpp` | P4.11, P4.12 | Wave G/H | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `35/35` Rust tests) |

#### Layer 6 — Ganesh Native Linux Backends: Vulkan & OpenGL/EGL (`66` active files, `~32,340` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.14 | `skia-rs-ganesh-vk-core` | `skia_rust_ganesh_vk_core` | **19 files (`6,483` lines):** `ganesh/vk/`: `GrVkCaps`, `GrVkUtil`, `GrVkTypesPriv`, `GrVkBackendSurface`, `GrVkBackendSemaphore`, `GrVkBuffer`, `GrVkImage`, `GrVkImageView`, `GrVkTexture`, `GrVkRenderTarget`, `GrVkTextureRenderTarget`, `GrVkFramebuffer`, `GrVkRenderPass`, `GrVkSampler`, `GrVkSamplerYcbcrConversion`, `GrVkSemaphore`, `GrVkDescriptorPool`, `GrVkDescriptorSet`, `GrVkDescriptorSetManager` | P4.3, P4.13 | Wave H (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `28/28` Rust tests) |
| P4.15 | `skia-rs-ganesh-vk-gpu` | `skia_rust_ganesh_vk_gpu` | **15 files (`8,091` lines):** `ganesh/vk/`: `GrVkCommandBuffer`, `GrVkCommandPool`, `GrVkOpsRenderPass`, `GrVkPipeline`, `GrVkPipelineState`, `GrVkPipelineStateBuilder`, `GrVkPipelineStateCache`, `GrVkPipelineStateDataManager`, `GrVkUniformHandler`, `GrVkVaryingHandler`, `GrVkMSAALoadManager`, `GrVkResourceProvider`, `GrVkContextThreadSafeProxy`, `GrVkDirectContext`, `GrVkGpu` | P4.14 | Wave I (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `25/25` Rust tests) |
| P4.16 | `skia-rs-ganesh-gl-core` | `skia_rust_ganesh_gl_core` | **15 files (`9,466` lines):** `ganesh/gl/`: `GrGLAssembleGLESInterfaceAutogen`, `GrGLAssembleGLInterfaceAutogen`, `GrGLAssembleHelpers`, `GrGLAssembleInterface`, `GrGLAssembleWebGLInterfaceAutogen`, `GrGLInterfaceAutogen`, `GrGLExtensions`, `GrGLCaps`, `GrGLContext`, `GrGLUtil`, `GrGLTypesPriv`, `GrGLBackendSurface`, `GrGLGLSL` + `egl/GrGLMakeEGLInterface`, `egl/GrGLMakeNativeInterface_egl` | P4.13 | Wave H (2-way w/ P4.14) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `23/23` Rust tests) |
| P4.17 | `skia-rs-ganesh-gl-gpu` | `skia_rust_ganesh_gl_gpu` | **17 files (`8,300` lines):** `ganesh/gl/`: `GrGLAttachment`, `GrGLBuffer`, `GrGLDirectContext`, `GrGLFinishCallbacks`, `GrGLGpu`, `GrGLGpuProgramCache`, `GrGLOpsRenderPass`, `GrGLProgram`, `GrGLProgramDataManager`, `GrGLRenderTarget`, `GrGLSemaphore`, `GrGLTexture`, `GrGLTextureRenderTarget`, `GrGLUniformHandler`, `GrGLVertexArray` + `builders/GrGLProgramBuilder`, `builders/GrGLShaderStringBuilder` | P4.16 | Wave I (2-way w/ P4.15) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `33/33` Rust tests) |

- **Checkpoint 4A Cleanup & Benchmarks (Complete):** Tagged `phase4a-pre-cleanup` → deleted all `314` ported Phase 4A C++ files & `17` toggles (unconditional safe Rust in `BUILD.gn`, `gn/gpu.gni`, `gn/sksl.gni`, `gn/skia_rust.gni`) → clean rebuild + full `verify_dm --phase4a` (`1,251/1,251` Rust tests, `2,654/2,654` CPU tests, `685/685` GPU tests, `1,000/1,000` CPU GMs, `7,032/7,032` Phase 2 image hashes, `3,792/3,792` Phase 3 SkSL hashes, `4,245/4,245` Ganesh GPU GM hashes) → Phase 4A A/B benchmarks logged in [`BENCHMARKS.md`](../BENCHMARKS.md) → tagged `phase4a-complete`.

---

### Sub-Phase 4B — Graphite Core, Precompile, Graphite Vulkan & Graphite Dawn (`149` active files → `10` crates)

#### Layer 0B — Graphite GPU Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.0b | `graphite-baseline` | `skia_rust_graphite_*` | Build read-only `skia-baseline` in `/tmp` with `skia_enable_graphite = true skia_use_vulkan = true skia_use_dawn = true skia_use_gl = true skia_use_egl = true`; run `dm` twice on Lavapipe (`--config grvk` and `--config grdawn_vk`) to record deterministic Graphite baselines in `baselines/phase4-gpu/` & `BASELINE.toml`; extend `tools/verify_dm` with `--phase4b` / `--phase4`; enable `skia_enable_graphite = true skia_use_dawn = true` in `skia-rewrite/out/Rust/args.gn` and verify 100% baseline parity; add 10 Phase 4B toggles to `gn/skia_rust.gni` | `phase4a-complete`, `cmake`, `libx11-xcb-dev`, Ninja ≥ 1.11 | Solo | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 + 685 tests`, `P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests`) |

#### Layer 7 — Graphite Foundations: Geometry, Layout, Buffers & Resources (`30` active files, `~8,357` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.18 | `skia-rs-graphite-geom` | `skia_rust_graphite_geom` | **11 files (`3,046` lines, 100% pure Rust):** `graphite/geom/*` (`AnalyticBlurMask`, `AnalyticRRectBlurMask`, `IntersectionTree`, `Shape`, `Transform`), `graphite/layout/*` (`StorageContext`, `UniformManager`), `graphite/buffer/*` (`Buffer`, `BufferManager`, `ClientMappedBufferManager`, `UploadBufferManager`) | P4.0b | Wave J (2-way) | **Done** (`P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests + 2656 CPU tests`, `21/21` Rust tests) |
| P4.19 | `skia-rs-graphite-core` | `skia_rust_graphite_core` | **19 files (`5,311` lines, 100% pure Rust):** `Caps`, `TextureFormat`, `TextureFormatXferFn`, `TextureInfo`, `BackendTexture`, `BackendSemaphore`, `YUVABackendTextures`, `GraphiteResourceKey`, `Resource`, `ResourceCache`, `ResourceProvider`, `ThreadSafeResourceProvider`, `ScratchResourceManager`, `GlobalCache`, `ProxyCache`, `Texture`, `TextureProxy`, `Sampler`, `SharedContext` | P4.0b | Wave J (2-way) | **Done** (`P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests + 2656 CPU tests`, `32/32` Rust tests) |

#### Layer 8 — Graphite Shaders, Paint Keys & Precompile (`22` active files, `~12,674` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.20 | `skia-rs-graphite-shaders` | `skia_rust_graphite_shaders` | **12 files (`8,736` lines, 100% pure Rust):** `ShaderCodeDictionary`, `ShaderInfo`, `PaintParams`, `PaintParamsKey`, `KeyContext`, `KeyHelpers`, `RuntimeEffectDictionary`, `SerializationUtils`, `GraphicsPipeline`, `ComputePipeline`, `PipelineManager` + `src/sksl/SkSLGraphiteModules.cpp` *(deferred from Phase 3)* | P4.18, P4.19 | Wave K (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` Rust tests) |
| P4.21 | `skia-rs-graphite-precompile` | `skia_rust_graphite_precompile` | **10 files (`3,938` lines, 100% pure Rust):** `PrecompileContext`, `PublicPrecompile` + all `8` `graphite/precompile/*.cpp` (`PaintOption`, `PaintOptions`, `PrecompileBlender`, `PrecompileColorFilter`, `PrecompileImageFilter`, `PrecompileMaskFilter`, `PrecompileRuntimeEffect`, `PrecompileShader`) | P4.20 | Wave L (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `39/39` Rust tests) |

#### Layer 9 — Graphite RenderSteps, Tasks, Atlas, Text & Device (`60` active files, `~21,986` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.22 | `skia-rs-graphite-render` | `skia_rust_graphite_render` | **18 files (`4,693` lines, 100% pure Rust):** `Renderer`, `RendererProvider` + all `16` active `graphite/render/*.cpp` RenderSteps (`AnalyticBlur`, `AnalyticRRect`, `AnalyticRRectBlur`, `BitmapText`, `CircularArc`, `CoverBounds`, `CoverageMask`, `Mesh`, `MiddleOutFan`, `PerEdgeAAQuad`, `SDFText`, `SDFTextLCD`, `TessellateCurves`, `TessellateStrokes`, `TessellateWedges`, `Vertices`) | P4.18, P4.20 | Wave K/L (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `26/26` Rust tests) |
| P4.23 | `skia-rs-graphite-tasks` | `skia_rust_graphite_tasks` | **19 files (`4,424` lines, 100% pure Rust):** `graphite/draw/*` (`5`), `graphite/task/*` (`8`), `graphite/compute/*` (`2`: `ComputeStep`, `DispatchGroup`), `CommandBuffer`, `GpuWorkSubmission`, `QueueManager`, `RenderPassDesc` | P4.22 | Wave M (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `32/32` Rust tests) |
| P4.24 | `skia-rs-graphite-device` | `skia_rust_graphite_device` | **23 files (`12,869` lines, 100% pure Rust):** `Context`, `ContextUtils`, `Recorder`, `Recording`, `Device`, `ClipStack`, `ClipAtlasManager`, `AtlasProvider`, `DrawAtlas`, `PathAtlas`, `RasterPathAtlas`, `RasterPathUtils`, `ComputePathAtlas`, `graphite/text/*` (`3`), `Surface_Graphite`, `Image_Base_Graphite`, `Image_Graphite`, `Image_YUVA_Graphite`, `ImageFactories`, `SpecialImage_Graphite`, `TextureUtils` | P4.21, P4.23 | Wave M/N | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `35/35` Rust tests) |

#### Layer 10 — Graphite Native Linux Backends: Vulkan & Dawn (`37` active files, `~16,435` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.25 | `skia-rs-graphite-vk-core` | `skia_rust_graphite_vk_core` | **13 files (`4,485` lines):** `graphite/vk/`: `VulkanCaps`, `VulkanGraphiteUtils`, `VulkanTextureInfo`, `VulkanBackendTexture`, `VulkanBackendSemaphore`, `VulkanBuffer`, `VulkanTexture`, `VulkanImageView`, `VulkanSampler`, `VulkanYcbcrConversion`, `VulkanFramebuffer`, `VulkanRenderPass`, `VulkanSharedContext` | P4.24 | Wave N (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` Rust tests) |
| P4.26 | `skia-rs-graphite-vk-exec` | `skia_rust_graphite_vk_exec` | **9 files (`5,753` lines):** `graphite/vk/`: `VulkanCommandBuffer`, `VulkanDescriptorPool`, `VulkanDescriptorSet`, `VulkanGraphicsPipeline`, `VulkanComputePipeline`, `VulkanSpirvTransforms`, `VulkanResourceProvider`, `VulkanQueueManager`, `vk/precompile/VulkanPrecompileShader` | P4.25 | Wave O (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 + 685 GPU tests`, `P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` crate / `1545/1545` workspace Rust tests) |
| P4.27 | `skia-rs-graphite-dawn` | `skia_rust_graphite_dawn` | **15 files (`6,197` lines):** All `15` `graphite/dawn/*.cpp` (`DawnAsyncWait`, `DawnBackendTexture`, `DawnBuffer`, `DawnCaps`, `DawnCommandBuffer`, `DawnComputePipeline`, `DawnErrorChecker`, `DawnGraphicsPipeline`, `DawnGraphiteUtils`, `DawnQueueManager`, `DawnResourceProvider`, `DawnSampler`, `DawnSharedContext`, `DawnTexture`, `DawnTextureInfo`) | P4.24 | Wave N/O (2-way w/ P4.25/26) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `28/28` Rust tests) |

- **Checkpoint 4B (Phase 4 Complete):** Tagged `phase4-pre-cleanup` → deleted all `149` ported Phase 4B C++ files (`148` under `src/gpu/graphite/` + `src/sksl/SkSLGraphiteModules.cpp`) & `10` Phase 4B toggles (unconditional safe Rust in `BUILD.gn`, `gn/graphite.gni`, `gn/sksl.gni`, `gn/skia_rust.gni`) → clean rebuild (`2,687/2,687` targets) + full Phase 1–4 verification (`1,545/1,545` Rust tests, `2,656/2,656` CPU tests, `685/685` Ganesh GPU tests, `552/552` Graphite GPU tests, `1,000/1,000` CPU GMs, `7,032/7,032` Phase 2 image hashes, `3,792/3,792` Phase 3 SkSL hashes, `4,245/4,245` Ganesh GPU GM hashes, `2,055/2,055` Graphite GPU GM hashes) → full Phase 4 A/B benchmarks + unified cross-phase sweeps logged in [`BENCHMARKS.md`](../BENCHMARKS.md) → tagged `phase4-complete`.

### Platform-Specific & Off-By-Default Files Deferred From Phase 4 (`97` of `560` files)
- **macOS/iOS Metal (`42` `.mm` files — *untestable on Mac locally at the moment*):** `src/gpu/mtl/` (`2`), `src/gpu/ganesh/mtl/` (`25`), `src/gpu/ganesh/surface/SkSurface_GaneshMtl.mm` (`1`), `src/gpu/graphite/mtl/` (`14`) — requires Apple Xcode + `Metal.framework`. Deferred to the cross-platform phase: pure-Rust Metal logic crates can be ported and unit-tested via `cargo test` on Linux, while the `.mm` Objective-C++ bridges will be explicitly labeled **untested on macOS** until verified on macOS hardware or a GitHub Actions `macos-14` runner.
- **Windows Direct3D 12 (`27` files):** `src/gpu/ganesh/d3d/` (`27`) — requires Windows + `d3d12.lib`/`dxgi.lib`/`d3dcompiler.lib` (Windows / WSL host pass).
- **Android `AHardwareBuffer` / NDK (`9` files):** `src/gpu/android/` (`2`), `GrAHardwareBuffer*` (`2`), `SkImage_GaneshFactories_Android`, `SkSurface_AndroidFactories`, `AHardwareBufferGL`, `AHardwareBufferVk`, `graphite/surface/Surface_AndroidFactories` — requires Android NDK / emulator pass.
- **Non-EGL OpenGL platform glue (`10` files):** `GrGLMakeNativeInterface_{none,android,iOS,mac,webgl,win}`, `GrGLMakeWinInterface`, `GrGLMakeEpoxyEGLInterface`, `GrGLMakeGLXInterface`, `GrGLMakeNativeInterface_glx`.
- **Off-by-default experimental / Chromium / VMA header wrapper (`9` files):** Experimental Graphite `Vello` (`2`) & `sparse_strips` (`5`), Chromium-only `GrVkSecondaryCBDrawContext` (`1`), and the 32-line `#define VMA_IMPLEMENTATION` third-party header wrapper `src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorWrapper.cpp` (`1`, retained alongside `third_party/externals/vulkanmemoryallocator`).

### Phase 4 Architectural Notes
- **`third_party/` & Driver API Boundary:** Every Skia GPU crate compiles under `#![forbid(unsafe_code)]` with zero external crates.io dependencies. All core GPU logic (`353` files across Shared GPU, GPU Text, Ganesh Core, Graphite Core & Precompile) is 100% pure safe Rust; low-level C API calls into system GPU drivers (`libvulkan.so.1`, `libEGL.so.1`), `third_party/externals/vulkanmemoryallocator`, and `third_party/externals/dawn` stay behind thin `skia-rs-ffi` + `src/rust_bridge/` shims.
- **Deterministic Headless Verification:** Running Mesa Lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`) for `vk`/`grvk`/`grdawn_vk` and headless Mesa EGL (`LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless`) for `gl`/`gles` keeps GPU verification 100% headless and deterministic across runs on Linux without needing a display server or hardware GPU.
