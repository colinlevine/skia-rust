/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.12 C++/Rust FFI bridge replacing
// `src/effects/imagefilters/SkRuntimeImageFilter.cpp`
// (member of `:skia` / `skia_effects_imagefilter_sources`).

#include "include/effects/SkImageFilters.h"

#include "include/core/SkData.h"
#include "include/core/SkFlattenable.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkImageFilterTypes.h"
#include "src/core/SkImageFilter_Base.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSpinlock.h"
#include "src/core/SkWriteBuffer.h"

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

using namespace skia_private;

// ============================================================================
// Compile-time ABI verification against `skia-rs-runtime-effect/src/types.rs`
// ============================================================================

static_assert(sizeof(SkRuntimeEffect::ChildType) == 4);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kShader) == 0);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kColorFilter) == 1);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kBlender) == 2);

static_assert(static_cast<uint32_t>(SkPicturePriv::kRuntimeImageFilterSampleRadius) == 97);
static_assert(static_cast<uint32_t>(SkPicturePriv::kRuntimeImageFilterRestrictedOutput) == 110);

struct RuntimeStrView {
    const uint8_t* data;
    size_t len;
};
static_assert(sizeof(RuntimeStrView) == 16);
static_assert(offsetof(RuntimeStrView, data) == 0);
static_assert(offsetof(RuntimeStrView, len) == 8);

struct RuntimeChildDesc {
    const uint8_t* name_data;
    size_t name_len;
    int32_t child_type;
};
static_assert(sizeof(RuntimeChildDesc) == 24);
static_assert(offsetof(RuntimeChildDesc, name_data) == 0);
static_assert(offsetof(RuntimeChildDesc, name_len) == 8);
static_assert(offsetof(RuntimeChildDesc, child_type) == 16);

struct RuntimeRectF {
    float left;
    float top;
    float right;
    float bottom;
};
static_assert(sizeof(RuntimeRectF) == sizeof(SkRect));
static_assert(offsetof(RuntimeRectF, left) == offsetof(SkRect, fLeft));
static_assert(offsetof(RuntimeRectF, top) == offsetof(SkRect, fTop));
static_assert(offsetof(RuntimeRectF, right) == offsetof(SkRect, fRight));
static_assert(offsetof(RuntimeRectF, bottom) == offsetof(SkRect, fBottom));

struct RuntimeIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};
static_assert(sizeof(RuntimeIRect) == sizeof(SkIRect));
static_assert(offsetof(RuntimeIRect, left) == offsetof(SkIRect, fLeft));
static_assert(offsetof(RuntimeIRect, top) == offsetof(SkIRect, fTop));
static_assert(offsetof(RuntimeIRect, right) == offsetof(SkIRect, fRight));
static_assert(offsetof(RuntimeIRect, bottom) == offsetof(SkIRect, fBottom));

struct RuntimeISize {
    int32_t width;
    int32_t height;
};
static_assert(sizeof(RuntimeISize) == sizeof(SkISize));
static_assert(offsetof(RuntimeISize, width) == offsetof(SkISize, fWidth));
static_assert(offsetof(RuntimeISize, height) == offsetof(SkISize, fHeight));

extern "C" {
bool skia_rs_runtime_image_filter_resolve_single_child(const uint8_t* requested,
                                                       size_t requested_len,
                                                       const RuntimeStrView* effect_children,
                                                       size_t effect_children_len,
                                                       RuntimeStrView* out_name);
bool skia_rs_runtime_image_filter_validate_args(float max_sample_radius,
                                                const RuntimeStrView* child_names,
                                                size_t child_names_len,
                                                size_t input_count,
                                                const RuntimeChildDesc* effect_children,
                                                size_t effect_children_len);
bool skia_rs_runtime_image_filter_affects_transparent_black(bool restrict_output_to_input_bounds);
RuntimeIRect skia_rs_runtime_image_filter_irect_outset(RuntimeIRect rect, RuntimeISize delta);
RuntimeIRect skia_rs_runtime_image_filter_irect_join(RuntimeIRect a, RuntimeIRect b);
RuntimeRectF skia_rs_runtime_image_filter_compute_fast_bounds(RuntimeRectF base_fast_bounds,
                                                              float max_sample_radius,
                                                              bool restrict_output_to_input_bounds);
bool skia_rs_runtime_image_filter_should_read_sample_radius(uint32_t picture_version);
bool skia_rs_runtime_image_filter_should_read_restricted_output(uint32_t picture_version);
}  // extern "C"

namespace {

RuntimeIRect to_ffi_irect(const SkIRect& r) {
    return RuntimeIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

SkIRect from_ffi_irect(RuntimeIRect r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

RuntimeRectF to_ffi_rect(const SkRect& r) {
    return RuntimeRectF{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

SkRect from_ffi_rect(RuntimeRectF r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

}  // namespace

// NOTE: Not in an anonymous namespace so that SkRuntimeShaderBuilder can friend it.
class SkRuntimeImageFilter final : public SkImageFilter_Base {
public:
    SkRuntimeImageFilter(const SkRuntimeShaderBuilder& builder,
                         float maxSampleRadius,
                         SkSpan<const std::string_view> childShaderNames,
                         SkSpan<const sk_sp<SkImageFilter>> inputs,
                         bool restrictOutputToInputBounds)
            : SkImageFilter_Base(inputs)
            , fRuntimeEffectBuilder(builder)
            , fMaxSampleRadius(maxSampleRadius)
            , fRestrictOutputToInputBounds(restrictOutputToInputBounds) {
        SkASSERT(maxSampleRadius >= 0.f);
        SkASSERT(childShaderNames.size() == inputs.size());
        fChildShaderNames.reserve_exact(SkToInt(childShaderNames.size()));
        for (std::string_view name : childShaderNames) {
            fChildShaderNames.push_back(SkString(name));
        }
    }

    SkRect computeFastBounds(const SkRect& src) const override;

protected:
    void flatten(SkWriteBuffer&) const override;

private:
    friend void ::SkRegisterRuntimeImageFilterFlattenable();
    SK_FLATTENABLE_HOOKS(SkRuntimeImageFilter)

    bool onAffectsTransparentBlack() const override {
        return skia_rs_runtime_image_filter_affects_transparent_black(
                fRestrictOutputToInputBounds);
    }

    MatrixCapability onGetCTMCapability() const override { return MatrixCapability::kTranslate; }

    skif::FilterResult onFilterImage(const skif::Context&) const override;

    skif::LayerSpace<SkIRect> onGetInputLayerBounds(
            const skif::Mapping& mapping,
            const skif::LayerSpace<SkIRect>& desiredOutput,
            std::optional<skif::LayerSpace<SkIRect>> contentBounds) const override;

    std::optional<skif::LayerSpace<SkIRect>> onGetOutputLayerBounds(
            const skif::Mapping& mapping,
            std::optional<skif::LayerSpace<SkIRect>> contentBounds) const override;

    skif::LayerSpace<SkIRect> applyMaxSampleRadius(
            const skif::Mapping& mapping,
            skif::LayerSpace<SkIRect> bounds) const {
        skif::LayerSpace<SkISize> maxSampleRadius =
                mapping.paramToLayer(
                        skif::ParameterSpace<SkSize>({fMaxSampleRadius, fMaxSampleRadius}))
                        .ceil();
        RuntimeIRect outset = skia_rs_runtime_image_filter_irect_outset(
                to_ffi_irect(SkIRect(bounds)),
                RuntimeISize{maxSampleRadius.width(), maxSampleRadius.height()});
        return skif::LayerSpace<SkIRect>(from_ffi_irect(outset));
    }

    mutable SkSpinlock fRuntimeEffectLock;
    mutable SkRuntimeShaderBuilder fRuntimeEffectBuilder;
    STArray<1, SkString> fChildShaderNames;
    float fMaxSampleRadius;
    bool fRestrictOutputToInputBounds;
};

sk_sp<SkImageFilter> SkImageFilters::RuntimeShader(const SkRuntimeShaderBuilder& builder,
                                                   SkScalar sampleRadius,
                                                   std::string_view childShaderName,
                                                   sk_sp<SkImageFilter> input,
                                                   bool restrictOutputToInputBounds) {
    auto children = builder.effect()->children();
    STArray<8, RuntimeStrView> childViews;
    childViews.reserve_exact(SkToInt(children.size()));
    for (const auto& c : children) {
        childViews.push_back(RuntimeStrView{
                reinterpret_cast<const uint8_t*>(c.name.data()), c.name.size()});
    }

    RuntimeStrView resolved{nullptr, 0};
    if (!skia_rs_runtime_image_filter_resolve_single_child(
                reinterpret_cast<const uint8_t*>(childShaderName.data()),
                childShaderName.size(),
                childViews.data(),
                childViews.size(),
                &resolved)) {
        return nullptr;
    }

    std::string_view resolvedName(reinterpret_cast<const char*>(resolved.data), resolved.len);
    return SkImageFilters::RuntimeShader(builder,
                                         sampleRadius,
                                         SkSpanFromRef(resolvedName),
                                         SkSpanFromRef(input),
                                         restrictOutputToInputBounds);
}

sk_sp<SkImageFilter> SkImageFilters::RuntimeShader(const SkRuntimeShaderBuilder& builder,
                                                   SkScalar maxSampleRadius,
                                                   SkSpan<const std::string_view> childShaderNames,
                                                   SkSpan<const sk_sp<SkImageFilter>> inputs,
                                                   bool restrictOutputToInputBounds) {
    STArray<8, RuntimeStrView> nameViews;
    nameViews.reserve_exact(SkToInt(childShaderNames.size()));
    for (std::string_view name : childShaderNames) {
        nameViews.push_back(
                RuntimeStrView{reinterpret_cast<const uint8_t*>(name.data()), name.size()});
    }

    auto children = builder.effect()->children();
    STArray<8, RuntimeChildDesc> childDescs;
    childDescs.reserve_exact(SkToInt(children.size()));
    for (const auto& c : children) {
        childDescs.push_back(RuntimeChildDesc{
                reinterpret_cast<const uint8_t*>(c.name.data()),
                c.name.size(),
                static_cast<int32_t>(c.type),
        });
    }

    if (!skia_rs_runtime_image_filter_validate_args(maxSampleRadius,
                                                    nameViews.data(),
                                                    nameViews.size(),
                                                    inputs.size(),
                                                    childDescs.data(),
                                                    childDescs.size())) {
        return nullptr;
    }

    return sk_sp<SkImageFilter>(new SkRuntimeImageFilter(
            builder, maxSampleRadius, childShaderNames, inputs, restrictOutputToInputBounds));
}

sk_sp<SkImageFilter> SkImageFilters::RuntimeShader(const SkRuntimeShaderBuilder& builder,
                                                   SkScalar maxSampleRadius,
                                                   std::string_view childShaderNames[],
                                                   const sk_sp<SkImageFilter> inputs[],
                                                   int inputCount,
                                                   bool restrictOutputToInputBounds) {
    if (inputCount < 0) {
        return nullptr;
    }
    return SkImageFilters::RuntimeShader(
            builder,
            maxSampleRadius,
            SK_UNSAFE_TODO(SkSpan<const std::string_view>(childShaderNames, inputCount)),
            SK_UNSAFE_TODO(SkSpan<const sk_sp<SkImageFilter>>(inputs, inputCount)),
            restrictOutputToInputBounds);
}

void SkRegisterRuntimeImageFilterFlattenable() {
    SK_REGISTER_FLATTENABLE(SkRuntimeImageFilter);
}

sk_sp<SkFlattenable> SkRuntimeImageFilter::CreateProc(SkReadBuffer& buffer) {
    SK_IMAGEFILTER_UNFLATTEN_COMMON(common, -1);
    if (common.cropRect()) {
        return nullptr;
    }

    if (!buffer.validate(buffer.allowSkSL())) {
        return nullptr;
    }

    SkString sksl;
    buffer.readString(&sksl);
    auto effect = SkMakeCachedRuntimeEffect(SkRuntimeEffect::MakeForShader, std::move(sksl));
    if (!buffer.validate(effect != nullptr)) {
        return nullptr;
    }

    sk_sp<SkData> uniforms = buffer.readByteArrayAsData();
    if (!buffer.validate(uniforms->size() == effect->uniformSize())) {
        return nullptr;
    }

    STArray<4, std::string_view> childShaderNames;
    STArray<4, SkString> childShaderNameStrings;
    childShaderNames.resize(common.inputCount());
    childShaderNameStrings.resize(common.inputCount());
    for (int i = 0; i < common.inputCount(); i++) {
        buffer.readString(&childShaderNameStrings[i]);
        childShaderNames[i] = childShaderNameStrings[i].c_str();
    }

    SkRuntimeShaderBuilder builder(std::move(effect), std::move(uniforms));

    for (const SkRuntimeEffect::Child& child : builder.effect()->children()) {
        std::string_view name = child.name;
        switch (child.type) {
            case SkRuntimeEffect::ChildType::kBlender:
                builder.child(name) = buffer.readBlender();
                break;
            case SkRuntimeEffect::ChildType::kColorFilter:
                builder.child(name) = buffer.readColorFilter();
                break;
            case SkRuntimeEffect::ChildType::kShader:
                builder.child(name) = buffer.readShader();
                break;
        }
    }

    float maxSampleRadius = 0.f;
    if (skia_rs_runtime_image_filter_should_read_sample_radius(buffer.getVersion())) {
        maxSampleRadius = buffer.readScalar();
    }

    bool restrictOutputToInputBounds = false;
    if (skia_rs_runtime_image_filter_should_read_restricted_output(buffer.getVersion())) {
        restrictOutputToInputBounds = buffer.readBool();
    }

    if (!buffer.isValid()) {
        return nullptr;
    }

    return SkImageFilters::RuntimeShader(
            builder,
            maxSampleRadius,
            childShaderNames,
            SK_UNSAFE_TODO(
                    SkSpan<const sk_sp<SkImageFilter>>(common.inputs(), common.inputCount())),
            restrictOutputToInputBounds);
}

void SkRuntimeImageFilter::flatten(SkWriteBuffer& buffer) const {
    this->SkImageFilter_Base::flatten(buffer);
    fRuntimeEffectLock.acquire();
    buffer.writeString(fRuntimeEffectBuilder.effect()->source().c_str());
    buffer.writeDataAsByteArray(fRuntimeEffectBuilder.uniforms().get());
    for (const SkString& name : fChildShaderNames) {
        buffer.writeString(name.c_str());
    }
    for (size_t x = 0; x < fRuntimeEffectBuilder.children().size(); x++) {
        buffer.writeFlattenable(fRuntimeEffectBuilder.children()[x].flattenable());
    }
    fRuntimeEffectLock.release();

    buffer.writeScalar(fMaxSampleRadius);
    buffer.writeBool(fRestrictOutputToInputBounds);
}

skif::FilterResult SkRuntimeImageFilter::onFilterImage(const skif::Context& ctx) const {
    using ShaderFlags = skif::FilterResult::ShaderFlags;

    const int inputCount = this->countInputs();
    SkASSERT(inputCount == fChildShaderNames.size());

    skif::Context inputCtx =
            ctx.withNewDesiredOutput(this->applyMaxSampleRadius(ctx.mapping(), ctx.desiredOutput()));
    skif::FilterResult::Builder builder{ctx};
    RuntimeIRect actualInputBounds{0, 0, 0, 0};
    for (int i = 0; i < inputCount; ++i) {
        skif::FilterResult childOutput = this->getChildOutput(i, inputCtx);
        actualInputBounds = skia_rs_runtime_image_filter_irect_join(
                actualInputBounds, to_ffi_irect(SkIRect(childOutput.layerBounds())));
        builder.add(std::move(childOutput),
                    inputCtx.desiredOutput(),
                    ShaderFlags::kNonTrivialSampling);
    }

    std::optional<skif::LayerSpace<SkIRect>> explicitOutput;
    if (fRestrictOutputToInputBounds) {
        explicitOutput = this->applyMaxSampleRadius(
                ctx.mapping(), skif::LayerSpace<SkIRect>(from_ffi_irect(actualInputBounds)));
    }

    return builder.eval(
            [&](SkSpan<sk_sp<SkShader>> inputs) {
                fRuntimeEffectLock.acquire();
                for (int i = 0; i < inputCount; i++) {
                    fRuntimeEffectBuilder.child(fChildShaderNames[i].c_str()) = inputs[i];
                }
                sk_sp<SkShader> shader = fRuntimeEffectBuilder.makeShader();

                for (int i = 0; i < inputCount; i++) {
                    fRuntimeEffectBuilder.child(fChildShaderNames[i].c_str()) = nullptr;
                }
                fRuntimeEffectLock.release();

                return shader;
            },
            explicitOutput,
            /*evaluateInParameterSpace=*/true);
}

skif::LayerSpace<SkIRect> SkRuntimeImageFilter::onGetInputLayerBounds(
        const skif::Mapping& mapping,
        const skif::LayerSpace<SkIRect>& desiredOutput,
        std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    const int inputCount = this->countInputs();
    if (inputCount <= 0) {
        return skif::LayerSpace<SkIRect>::Empty();
    } else {
        skif::LayerSpace<SkIRect> requiredInput =
                this->applyMaxSampleRadius(mapping, desiredOutput);

        RuntimeIRect merged{0, 0, 0, 0};
        for (int i = 0; i < inputCount; ++i) {
            skif::LayerSpace<SkIRect> childIn =
                    this->getChildInputLayerBounds(i, mapping, requiredInput, contentBounds);
            merged = skia_rs_runtime_image_filter_irect_join(
                    merged, to_ffi_irect(SkIRect(childIn)));
        }
        return skif::LayerSpace<SkIRect>(from_ffi_irect(merged));
    }
}

std::optional<skif::LayerSpace<SkIRect>> SkRuntimeImageFilter::onGetOutputLayerBounds(
        const skif::Mapping& mapping,
        std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    if (fRestrictOutputToInputBounds) {
        const int inputCount = this->countInputs();
        bool childIsUnbounded = false;
        RuntimeIRect childOutput{0, 0, 0, 0};
        for (int i = 0; i < inputCount; ++i) {
            auto o = this->getChildOutputLayerBounds(i, mapping, contentBounds);
            if (o) {
                childOutput = skia_rs_runtime_image_filter_irect_join(
                        childOutput, to_ffi_irect(SkIRect(*o)));
            } else {
                childIsUnbounded = true;
            }
        }
        if (!childIsUnbounded) {
            return this->applyMaxSampleRadius(
                    mapping, skif::LayerSpace<SkIRect>(from_ffi_irect(childOutput)));
        }
    }
    return skif::LayerSpace<SkIRect>::Unbounded();
}

SkRect SkRuntimeImageFilter::computeFastBounds(const SkRect& src) const {
    RuntimeRectF base =
            fRestrictOutputToInputBounds ? to_ffi_rect(this->SkImageFilter::computeFastBounds(src))
                                         : RuntimeRectF{0.f, 0.f, 0.f, 0.f};
    return from_ffi_rect(skia_rs_runtime_image_filter_compute_fast_bounds(
            base, fMaxSampleRadius, fRestrictOutputToInputBounds));
}
