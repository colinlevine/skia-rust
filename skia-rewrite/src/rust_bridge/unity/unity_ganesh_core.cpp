// Unity TU: :gpu (Ganesh core, geometry, resources, glsl, effects, atlas-text)
// Work around missing include-guard #define in upstream src/gpu/GlobalResourceStats.h.
#include "src/gpu/GlobalResourceStats.h"
#ifndef skgpu_GlobalResourceStats_DEFINED
#define skgpu_GlobalResourceStats_DEFINED
#endif

#include "../GaneshCoreTypes_rust.cpp"
#include "../GaneshCapsStyle_rust.cpp"
#include "../GaneshQuadShape_rust.cpp"
#include "../GaneshTriangulator_rust.cpp"
#include "../GaneshTessellate_rust.cpp"
#include "../GaneshBuffersGpu_rust.cpp"
#include "../GaneshProxies_rust.cpp"
#include "../GaneshResourceCache_rust.cpp"
#include "../GaneshAtlas_rust.cpp"
#include "../GaneshAtlasText_rust.cpp"
#include "../GaneshProcessors_rust.cpp"
#include "../GaneshPipelineProgram_rust.cpp"
#include "../GaneshGlslBuilders_rust.cpp"
#include "../GaneshAnalyticEffects_rust.cpp"
#include "../GaneshGeoXferEffects_rust.cpp"
#include "../GaneshGradients_rust.cpp"
#include "../GaneshTextureEffects_rust.cpp"
