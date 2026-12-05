/*
 * Copyright 2020 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#ifndef SkottieKeyframeAnimator_DEFINED
#define SkottieKeyframeAnimator_DEFINED

#include "include/core/SkRefCnt.h"
#include "include/private/SkNoncopyable.h"
#include "modules/skottie/src/animator/Animator.h"

#include <cstdint>

struct SkiaRsKeyframeTrack;

namespace skjson {
class ArrayValue;
class ObjectValue;
class Value;
}  // namespace skjson

namespace skottie {
class ExpressionManager;
}

namespace skottie::internal {

class AnimationBuilder;

struct Keyframe {
    struct Value {
        enum class Type { kIndex, kScalar };
        union { uint32_t idx; float flt; };
    };
};

class KeyframeAnimator : public Animator {
public:
    ~KeyframeAnimator() override;
    bool isConstant() const;

protected:
    explicit KeyframeAnimator(SkiaRsKeyframeTrack* track) : fTrack(track) {}

    struct LERPInfo {
        float           weight;
        Keyframe::Value vrec0, vrec1;
    };

    LERPInfo getLERPInfo(float t) const;
    SkiaRsKeyframeTrack* track() const { return fTrack; }

private:
    mutable SkiaRsKeyframeTrack* fTrack;
};

class AnimatorBuilder : public SkNoncopyable {
public:
    virtual ~AnimatorBuilder();

    virtual sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder&,
                                                      const skjson::ArrayValue&) = 0;
    virtual sk_sp<Animator> makeFromExpression(ExpressionManager&, const char*) = 0;
    virtual bool parseValue(const AnimationBuilder&, const skjson::Value&) const = 0;

protected:
    explicit AnimatorBuilder(Keyframe::Value::Type ty) : fType(ty) {}

    virtual bool parseKFValue(const AnimationBuilder&, const skjson::ObjectValue&,
                              const skjson::Value&, Keyframe::Value*) = 0;

    SkiaRsKeyframeTrack* parseKeyframes(const AnimationBuilder&, const skjson::ArrayValue&);

private:
    const Keyframe::Value::Type fType;
};

template <typename T>
T Lerp(const T& a, const T& b, float t) { return a + (b - a) * t; }

}  // namespace skottie::internal

#endif  // SkottieKeyframeAnimator_DEFINED
