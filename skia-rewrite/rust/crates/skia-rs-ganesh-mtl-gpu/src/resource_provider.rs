//! Safe Rust Metal resource provider caches & MSAA load shader (`GrMtlResourceProvider.mm`).

use std::collections::{HashMap, VecDeque};

/// Exact Metal Shading Language source for `GrMtlResourceProvider::findOrCreateMSAALoadPipeline`.
pub const MSAA_LOAD_MSL_SOURCE: &str = concat!(
    "#include <metal_stdlib>\n",
    "#include <simd/simd.h>\n",
    "using namespace metal;\n",
    "\n",
    "typedef struct {\n",
    "    float4 position [[position]];\n",
    "} VertexOutput;\n",
    "\n",
    "typedef struct {\n",
    "    float4 uPosXform;\n",
    "    uint2 uTextureSize;\n",
    "} VertexUniforms;\n",
    "\n",
    "vertex VertexOutput vertexMain(constant VertexUniforms& uniforms [[buffer(0)]],\n",
    "                               uint vertexID [[vertex_id]]) {\n",
    "    VertexOutput out;\n",
    "    float2 position = float2(float(vertexID >> 1), float(vertexID & 1));\n",
    "    out.position.xy = position * uniforms.uPosXform.xy + uniforms.uPosXform.zw;\n",
    "    out.position.zw = float2(0.0, 1.0);\n",
    "    return out;\n",
    "}\n",
    "\n",
    "fragment float4 fragmentMain(VertexOutput in [[stage_in]],\n",
    "                             texture2d<half> colorMap [[texture(0)]]) {\n",
    "    uint2 coords = uint2(in.position.x, in.position.y);",
    "    half4 colorSample   = colorMap.read(coords);\n",
    "    return float4(colorSample);\n",
    "}"
);

/// Null-terminated C string bytes for `MSAA_LOAD_MSL_SOURCE`.
pub const MSAA_LOAD_MSL_SOURCE_CSTR: &[u8] = concat!(
    "#include <metal_stdlib>\n",
    "#include <simd/simd.h>\n",
    "using namespace metal;\n",
    "\n",
    "typedef struct {\n",
    "    float4 position [[position]];\n",
    "} VertexOutput;\n",
    "\n",
    "typedef struct {\n",
    "    float4 uPosXform;\n",
    "    uint2 uTextureSize;\n",
    "} VertexUniforms;\n",
    "\n",
    "vertex VertexOutput vertexMain(constant VertexUniforms& uniforms [[buffer(0)]],\n",
    "                               uint vertexID [[vertex_id]]) {\n",
    "    VertexOutput out;\n",
    "    float2 position = float2(float(vertexID >> 1), float(vertexID & 1));\n",
    "    out.position.xy = position * uniforms.uPosXform.xy + uniforms.uPosXform.zw;\n",
    "    out.position.zw = float2(0.0, 1.0);\n",
    "    return out;\n",
    "}\n",
    "\n",
    "fragment float4 fragmentMain(VertexOutput in [[stage_in]],\n",
    "                             texture2d<half> colorMap [[texture(0)]]) {\n",
    "    uint2 coords = uint2(in.position.x, in.position.y);",
    "    half4 colorSample   = colorMap.read(coords);\n",
    "    return float4(colorSample);\n",
    "}\0"
)
.as_bytes();

/// Key identifying a cached MSAA-load render pipeline.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MsaaLoadPipelineKey {
    pub color_format: u32,
    pub sample_count: i32,
    pub stencil_format: u32,
}

/// Lookup index for `GrMtlResourceProvider::fMSAALoadPipelines`.
#[derive(Clone, Debug, Default)]
pub struct MsaaLoadPipelineCache {
    keys: Vec<MsaaLoadPipelineKey>,
}

impl MsaaLoadPipelineCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds an existing pipeline index or returns `None`.
    pub fn find(&self, key: MsaaLoadPipelineKey) -> Option<usize> {
        self.keys.iter().position(|k| *k == key)
    }

    /// Inserts a newly created MSAA load pipeline key and returns its index.
    pub fn insert(&mut self, key: MsaaLoadPipelineKey) -> usize {
        let idx = self.keys.len();
        self.keys.push(key);
        idx
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }
}

/// Mirrors `GrThreadSafePipelineBuilder::Stats::ProgramCacheResult`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProgramCacheResult {
    Hit = 0,
    Miss = 1,
    Partial = 2,
}

/// Action required by `PipelineStateCache::onRefPipelineState`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PipelineCacheLookupAction {
    Hit = 0,
    PromotePrecompiled = 1,
    CompileMiss = 2,
}

/// Mirrors the state of an entry in `GrMtlResourceProvider::PipelineStateCache`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PipelineEntryState {
    Precompiled,
    Compiled,
}

/// Statistics tracked by `PipelineStateCache`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PipelineCacheStats {
    pub compilation_successes: u64,
    pub compilation_failures: u64,
    pub partial_compilation_successes: u64,
    pub inline_hits: u64,
    pub inline_misses: u64,
    pub inline_partials: u64,
    pub inline_failures: u64,
    pub evictions: u64,
}

/// Pure-Rust LRU state machine mirroring `GrMtlResourceProvider::PipelineStateCache`.
///
/// Tracks program descriptor keys, precompiled vs fully compiled state, LRU eviction
/// order bounded by `max_count`, and compilation/cache statistics.
#[derive(Clone, Debug)]
pub struct PipelineStateCacheTracker {
    max_count: usize,
    entries: HashMap<Vec<u8>, PipelineEntryState>,
    lru_order: VecDeque<Vec<u8>>,
    stats: PipelineCacheStats,
}

impl PipelineStateCacheTracker {
    pub fn new(max_count: usize) -> Self {
        Self {
            max_count,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
            stats: PipelineCacheStats::default(),
        }
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn max_count(&self) -> usize {
        self.max_count
    }

    pub fn stats(&self) -> PipelineCacheStats {
        self.stats
    }

    fn touch(&mut self, key: &[u8]) {
        if let Some(pos) = self.lru_order.iter().position(|k| k.as_slice() == key) {
            if let Some(k) = self.lru_order.remove(pos) {
                self.lru_order.push_back(k);
            }
        }
    }

    fn insert_entry(&mut self, key: Vec<u8>, state: PipelineEntryState) -> Option<Vec<u8>> {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), state);
            self.touch(&key);
            return None;
        }
        let mut evicted = None;
        if self.max_count > 0 && self.entries.len() >= self.max_count {
            if let Some(oldest) = self.lru_order.pop_front() {
                self.entries.remove(&oldest);
                self.stats.evictions += 1;
                evicted = Some(oldest);
            }
        }
        if self.max_count > 0 {
            self.entries.insert(key.clone(), state);
            self.lru_order.push_back(key);
        }
        evicted
    }

    /// Queries the cache for a program descriptor key.
    pub fn lookup(&mut self, key: &[u8]) -> PipelineCacheLookupAction {
        match self.entries.get(key).copied() {
            Some(PipelineEntryState::Compiled) => {
                self.touch(key);
                PipelineCacheLookupAction::Hit
            }
            Some(PipelineEntryState::Precompiled) => {
                self.touch(key);
                PipelineCacheLookupAction::PromotePrecompiled
            }
            None => PipelineCacheLookupAction::CompileMiss,
        }
    }

    /// Records the result of promoting a precompiled entry into a compiled pipeline state.
    pub fn record_promote_result(
        &mut self,
        key: &[u8],
        succeeded: bool,
        is_inline: bool,
    ) -> ProgramCacheResult {
        if succeeded {
            self.entries
                .insert(key.to_vec(), PipelineEntryState::Compiled);
            self.stats.partial_compilation_successes += 1;
            if is_inline {
                self.stats.inline_partials += 1;
            }
            ProgramCacheResult::Partial
        } else {
            self.stats.compilation_failures += 1;
            if is_inline {
                self.stats.inline_failures += 1;
            }
            ProgramCacheResult::Hit
        }
    }

    /// Records the result of compiling a cache-miss pipeline state.
    pub fn record_miss_result(
        &mut self,
        key: Vec<u8>,
        succeeded: bool,
        is_inline: bool,
    ) -> Option<Vec<u8>> {
        if succeeded {
            self.stats.compilation_successes += 1;
            if is_inline {
                self.stats.inline_misses += 1;
            }
            self.insert_entry(key, PipelineEntryState::Compiled)
        } else {
            self.stats.compilation_failures += 1;
            if is_inline {
                self.stats.inline_failures += 1;
            }
            None
        }
    }

    /// Records an inline cache hit.
    pub fn record_hit(&mut self, is_inline: bool) {
        if is_inline {
            self.stats.inline_hits += 1;
        }
    }

    /// Checks whether a precompiled shader key already exists; if not, registers it on success.
    pub fn contains(&self, key: &[u8]) -> bool {
        self.entries.contains_key(key)
    }

    pub fn insert_precompiled(&mut self, key: Vec<u8>) -> Option<Vec<u8>> {
        self.insert_entry(key, PipelineEntryState::Precompiled)
    }

    pub fn reset(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
    }
}
