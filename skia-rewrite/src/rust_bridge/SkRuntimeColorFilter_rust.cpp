/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.12 C++/Rust FFI bridge replacing
// `src/effects/colorfilters/SkRuntimeColorFilter.cpp`
// (member of `:skia` / `skia_effects_sources`).

#include "src/effects/colorfilters/SkRuntimeColorFilter.h"

#include "include/core/SkCapabilities.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/effects/SkLumaColorFilter.h"
#include "include/effects/SkOverdrawColorFilter.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/private/SkTArray.h"
#include "src/core/SkColorData.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkWriteBuffer.h"
#include "src/shaders/SkShaderBase.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"

#include <array>
#include <cstdint>
#include <string>
#include <utility>

#if defined(SK_BUILD_FOR_DEBUGGER)
constexpr bool kLenientSkSLDeserialization = true;
#else
constexpr bool kLenientSkSLDeserialization = false;
#endif

// ============================================================================
// Compile-time ABI verification against `skia-rs-runtime-effect`
// ============================================================================

static_assert(static_cast<uint32_t>(SkPicturePriv::kSerializeStableKeys) == 108);
static_assert(SkOverdrawColorFilter::kNumColors == 6);
static_assert(sizeof(SkColor) == sizeof(uint32_t));
static_assert(sizeof(SkPMColor4f) == 4 * sizeof(float));
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLerp) == 526);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLuma) == 527);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kOverdraw) == 528);

extern "C" {
bool skia_rs_runtime_should_serialize_stable_key(uint32_t stable_key);
bool skia_rs_runtime_should_read_stable_key(uint32_t picture_version);
bool skia_rs_runtime_is_valid_missing_known_effect_key(uint32_t candidate_stable_key);
int32_t skia_rs_runtime_classify_lerp_color_filter(float weight,
                                                   bool has_cf0,
                                                   bool has_cf1,
                                                   bool same_cf);
void skia_rs_runtime_overdraw_colors_to_premul_f32(const uint32_t* colors, float* out_rgba24);
}  // extern "C"

SkRuntimeColorFilter::SkRuntimeColorFilter(sk_sp<SkRuntimeEffect> effect,
                                           sk_sp<const SkData> uniforms,
                                           SkSpan<const SkRuntimeEffect::ChildPtr> children)
        : fEffect(std::move(effect))
        , fUniforms(std::move(uniforms))
        , fChildren(children.begin(), children.end()) {}

bool SkRuntimeColorFilter::appendStages(const SkStageRec& rec, bool) const {
    if (!SkRuntimeEffectPriv::CanDraw(SkCapabilities::RasterBackend().get(), fEffect.get())) {
        return false;
    }
    if (const SkSL::RP::Program* program = fEffect->getRPProgram(/*debugTrace=*/nullptr)) {
        SkSpan<const float> uniforms = SkRuntimeEffectPriv::UniformsAsSpan(
                fEffect->uniforms(),
                fUniforms,
                /*alwaysCopyIntoAlloc=*/false,
                rec.fDstCS,
                rec.fAlloc);
        SkShaders::MatrixRec matrix(SkMatrix::I());
        matrix.markCTMApplied();
        RuntimeEffectRPCallbacks callbacks(rec, matrix, fChildren, fEffect->fSampleUsages);
        return program->appendStages(rec.fPipeline, rec.fAlloc, &callbacks, uniforms);
    }
    return false;
}

bool SkRuntimeColorFilter::onIsAlphaUnchanged() const {
    return fEffect->isAlphaUnchanged();
}

void SkRuntimeColorFilter::flatten(SkWriteBuffer& buffer) const {
    if (skia_rs_runtime_should_serialize_stable_key(fEffect->fStableKey)) {
        buffer.write32(fEffect->fStableKey);
    } else {
        buffer.write32(0);
        buffer.writeString(fEffect->source().c_str());
    }
    buffer.writeDataAsByteArray(fUniforms.get());
    SkRuntimeEffectPriv::WriteChildEffects(buffer, fChildren);
}

SkRuntimeEffect* SkRuntimeColorFilter::asRuntimeEffect() const {
    return fEffect.get();
}

sk_sp<SkFlattenable> SkRuntimeColorFilter::CreateProc(SkReadBuffer& buffer) {
    if (!buffer.validate(buffer.allowSkSL())) {
        return nullptr;
    }

    sk_sp<SkRuntimeEffect> effect;
    if (skia_rs_runtime_should_read_stable_key(buffer.getVersion())) {
        uint32_t candidateStableKey = buffer.readUInt();
        effect = SkKnownRuntimeEffects::MaybeGetKnownRuntimeEffect(candidateStableKey);
        if (!effect &&
            !buffer.validate(
                    skia_rs_runtime_is_valid_missing_known_effect_key(candidateStableKey))) {
            return nullptr;
        }
    }

    if (!effect) {
        SkString sksl;
        buffer.readString(&sksl);
        effect = SkMakeCachedRuntimeEffect(SkRuntimeEffect::MakeForColorFilter, std::move(sksl));
    }
    if constexpr (!kLenientSkSLDeserialization) {
        if (!buffer.validate(effect != nullptr)) {
            return nullptr;
        }
    }

    sk_sp<SkData> uniforms = buffer.readByteArrayAsData();

    skia_private::STArray<4, SkRuntimeEffect::ChildPtr> children;
    if (!SkRuntimeEffectPriv::ReadChildEffects(buffer, effect.get(), &children)) {
        return nullptr;
    }

    if constexpr (kLenientSkSLDeserialization) {
        if (!effect) {
            SkDebugf("Serialized SkSL failed to compile. Ignoring/dropping SkSL color filter.\n");
            return nullptr;
        }
    }

    return effect->makeColorFilter(std::move(uniforms), SkSpan(children));
}

/////////////////////////////////////////////////////////////////////////////////////////////////

sk_sp<SkColorFilter> SkColorFilters::Lerp(float weight,
                                          sk_sp<SkColorFilter> cf0,
                                          sk_sp<SkColorFilter> cf1) {
    using namespace SkKnownRuntimeEffects;

    constexpr int32_t kLerpReturnNull = 0;
    constexpr int32_t kLerpReturnCf0 = 1;
    constexpr int32_t kLerpReturnCf1 = 2;
    constexpr int32_t kLerpMakeEffect = 3;

    switch (skia_rs_runtime_classify_lerp_color_filter(
            weight, cf0 != nullptr, cf1 != nullptr, cf0 == cf1)) {
        case kLerpReturnNull:
            return nullptr;
        case kLerpReturnCf0:
            return cf0;
        case kLerpReturnCf1:
            return cf1;
        case kLerpMakeEffect: {
            const SkRuntimeEffect* lerpEffect = GetKnownRuntimeEffect(StableKey::kLerp);
            std::array<SkRuntimeEffect::ChildPtr, 2> inputs = {{cf0, cf1}};
            return lerpEffect->makeColorFilter(SkData::MakeWithCopy(&weight, sizeof(weight)),
                                               SkSpan(inputs));
        }
        default:
            SkUNREACHABLE;
    }
}

sk_sp<SkColorFilter> SkLumaColorFilter::Make() {
    using namespace SkKnownRuntimeEffects;

    const SkRuntimeEffect* lumaEffect = GetKnownRuntimeEffect(StableKey::kLuma);
    return lumaEffect->makeColorFilter(SkData::MakeEmpty());
}

sk_sp<SkColorFilter> SkOverdrawColorFilter::MakeWithSkColors(
        SkSpan<const SkColor, kNumColors> colors) {
    using namespace SkKnownRuntimeEffects;

    const SkRuntimeEffect* overdrawEffect = GetKnownRuntimeEffect(StableKey::kOverdraw);

    auto data = SkData::MakeUninitialized(kNumColors * sizeof(SkPMColor4f));
    skia_rs_runtime_overdraw_colors_to_premul_f32(
            colors.data(), static_cast<float*>(data->writable_data()));
    return overdrawEffect->makeColorFilter(std::move(data));
}

sk_sp<SkColorFilter> SkOverdrawColorFilter::MakeWithSkColors(const SkColor colors[kNumColors]) {
    return MakeWithSkColors(
            SK_UNSAFE_TODO(SkSpan<const SkColor, kNumColors>(colors, kNumColors)));
}
