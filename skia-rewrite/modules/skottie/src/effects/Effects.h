/*
 * Copyright 2019 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#ifndef SkottieEffects_DEFINED
#define SkottieEffects_DEFINED

#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/private/SkNoncopyable.h"
#include "modules/jsonreader/SkJSONReader.h"  // IWYU pragma: keep
#include "modules/sksg/include/SkSGRenderNode.h"

#include <cstddef>

namespace skottie::internal {

class AnimationBuilder;
class CompositionBuilder;

class EffectBuilder final : public SkNoncopyable {
public:
    EffectBuilder(const AnimationBuilder*, const SkSize&, CompositionBuilder*);

    sk_sp<sksg::RenderNode> attachEffects(const skjson::ArrayValue&,
                                          sk_sp<sksg::RenderNode>) const;
    sk_sp<sksg::RenderNode> attachStyles(const skjson::ArrayValue&,
                                         sk_sp<sksg::RenderNode>) const;

    static const skjson::Value& GetPropValue(const skjson::ArrayValue& jprops, size_t prop_index);

    struct LayerContent {
        sk_sp<sksg::RenderNode> fContent;
        SkSize                  fSize;
    };
    LayerContent getLayerContent(int layer_index) const;

private:
    const AnimationBuilder* fBuilder;
    CompositionBuilder*     fCompBuilder;
    const SkSize            fLayerSize;
};

}  // namespace skottie::internal

#endif  // SkottieEffects_DEFINED
