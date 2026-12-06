// Unity TU: :graphite (Graphite geom, core, shaders, precompile)
// Work around missing include-guard #define in upstream src/gpu/GlobalResourceStats.h.
#include "src/gpu/GlobalResourceStats.h"
#ifndef skgpu_GlobalResourceStats_DEFINED
#define skgpu_GlobalResourceStats_DEFINED
#endif

#include "../GraphiteGeom_rust.cpp"
#include "../GraphiteCapsFormats_rust.cpp"
#include "../GraphiteBuffer_rust.cpp"
#include "../GraphiteResourceTypes_rust.cpp"
#include "../GraphiteResourceCache_rust.cpp"
#include "../GraphiteSharedContext_rust.cpp"
#include "../GraphiteCommandQueue_rust.cpp"
#include "../GraphiteCompute_rust.cpp"
#include "../GraphiteKeyHelpers_rust.cpp"
#include "../GraphitePaintKey_rust.cpp"
#include "../GraphiteShaderDict_rust.cpp"
#include "../GraphitePipelines_rust.cpp"
#include "../GraphitePrecompileContext_rust.cpp"
#include "../SkSLGraphiteModules_rust.cpp"
#if defined(SK_ENABLE_PRECOMPILE)
#include "../GraphitePrecompileEffects_rust.cpp"
#include "../GraphitePrecompilePaint_rust.cpp"
#endif
