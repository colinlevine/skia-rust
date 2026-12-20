/*
 * Thin C++ bridge for modules/skottie/src/{layers,layers/shapelayer,text}/ (25 upstream files).
 * All layer/shape/text math, dispatch, modulation, layout, and break-intersection logic lives in
 * `#![forbid(unsafe_code)]` Rust (`skia-rs-skottie-layers`), called via `gen/skia_rs_skottie_layers.h`.
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkContourMeasure.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkFourByteTag.h"
#include "include/core/SkImage.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkTrimPathEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/utils/SkTextUtils.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/include/SlotManager.h"
#include "modules/skottie/include/TextShaper.h"
#include "modules/skottie/src/Adapter.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/layers/shapelayer/ShapeLayer.h"
#include "modules/skottie/src/text/Font.h"
#include "modules/skottie/src/text/RangeSelector.h"
#include "modules/skottie/src/text/TextAdapter.h"
#include "modules/skottie/src/text/TextAnimator.h"
#include "modules/skottie/src/text/TextValue.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGDraw.h"
#include "modules/sksg/include/SkSGGeometryEffect.h"
#include "modules/sksg/include/SkSGGeometryNode.h"
#include "modules/sksg/include/SkSGGradient.h"
#include "modules/sksg/include/SkSGGroup.h"
#include "modules/sksg/include/SkSGImage.h"
#include "modules/sksg/include/SkSGMerge.h"
#include "modules/sksg/include/SkSGNode.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGPath.h"
#include "modules/sksg/include/SkSGRect.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "modules/sksg/src/SkSGTransformPriv.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTSearch.h"
#include "src/rust_bridge/gen/skia_rs_skottie_layers.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <limits>
#include <memory>
#include <optional>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace {

static_assert(sizeof(FfiGradientColorStop) == sizeof(sksg::Gradient::ColorStop));
static_assert(sizeof(FfiDomainSpan) == sizeof(skottie::internal::TextAnimator::DomainSpan));
static_assert(sizeof(FfiResolvedTextProps) == sizeof(skottie::internal::TextAnimator::ResolvedProps));
static_assert(sizeof(FfiTextModulator) ==
              sizeof(skottie::internal::TextAnimator::AnimatedPropsModulator));

inline SkMatrix mat3_from_f32(const float m[9]) {
    SkMatrix out;
    out.set9(m);
    return out;
}

inline SkM44 m44_from_col_major(const float cm[16]) { return SkM44::ColMajor(cm); }

inline const uint8_t* u8_ptr(const char* p) { return reinterpret_cast<const uint8_t*>(p); }

static constexpr SkPaint::Join kPaintJoins[] = {
    SkPaint::kMiter_Join, SkPaint::kRound_Join, SkPaint::kBevel_Join,
};
static constexpr SkPaint::Cap kPaintCaps[] = {
    SkPaint::kButt_Cap, SkPaint::kRound_Cap, SkPaint::kSquare_Cap,
};

template <typename Fn>
class FnAnimator final : public skottie::internal::Animator {
public:
    explicit FnAnimator(Fn&& fn) : fFn(std::move(fn)) {}
private:
    StateChanged onSeek(float t) override { return fFn(t); }
    Fn fFn;
};

template <typename Fn>
sk_sp<skottie::internal::Animator> make_fn_animator(Fn&& fn) {
    return sk_make_sp<FnAnimator<std::decay_t<Fn>>>(std::forward<Fn>(fn));
}

template <typename NodeT, typename StateT, typename SyncFn>
class FnAdapter final : public skottie::internal::AnimatablePropertyContainer {
public:
    template <typename BindFn>
    FnAdapter(sk_sp<NodeT> node, StateT state, BindFn&& bind_fn, SyncFn&& sync_fn)
        : fNode(std::move(node)), fState(std::move(state)), fSync(std::move(sync_fn)) {
        bind_fn(*this, fNode, fState);
    }
    const sk_sp<NodeT>& node() const { return fNode; }
    using skottie::internal::AnimatablePropertyContainer::attachDiscardableAdapter;
private:
    void onSync() override { fSync(fNode, fState); }
    sk_sp<NodeT> fNode;
    StateT       fState;
    SyncFn       fSync;
};

template <typename NodeT, typename StateT, typename BindFn, typename SyncFn>
sk_sp<NodeT> attach_fn_adapter(const skottie::internal::AnimationBuilder& abuilder,
                               sk_sp<NodeT> node, StateT state,
                               BindFn&& bind_fn, SyncFn&& sync_fn) {
    auto adapter = sk_make_sp<FnAdapter<NodeT, StateT, std::decay_t<SyncFn>>>(
            std::move(node), std::move(state), std::forward<BindFn>(bind_fn),
            std::forward<SyncFn>(sync_fn));
    auto out = adapter->node();
    abuilder.attachDiscardableAdapter(std::move(adapter));
    return out;
}

} // namespace

// ============================================================================
// 1–6. Layers: Audio, Footage, Null, Precomp, Solid, TextLayer
// ============================================================================

namespace skottie::internal {

sk_sp<sksg::RenderNode> AnimationBuilder::attachAudioLayer(const skjson::ObjectValue& jlayer,
                                                           LayerInfo* layer_info) const {
    if (const ScopedAssetRef audio_asset(this, jlayer); audio_asset) {
        const auto& jaudio = *audio_asset;
        const skjson::StringValue *name = jaudio["p"], *path = jaudio["u"], *id = jaudio["id"];
        if (name && path && id) {
            if (auto track = fResourceProvider->loadAudioAsset(path->begin(), name->begin(), id->begin())) {
                const float in_pt = layer_info->fInPoint, out_pt = layer_info->fOutPoint, fps = fFrameRate;
                fCurrentAnimatorScope->push_back(make_fn_animator([t = std::move(track), in_pt, out_pt, fps](float time) {
                    t->seek(skia_rs_skottie_layers_audio_seek_time(time, in_pt, out_pt, fps));
                    return false;
                }));
            } else {
                this->log(Logger::Level::kWarning, nullptr, "Could not load audio asset '%s'.", name->begin());
            }
        }
    }
    return nullptr;
}

namespace {

SkMatrix image_matrix(const ImageAsset::FrameData& frame_data, const SkISize& dest_size) {
    float bounds[4] = {0, 0, 0, 0}, fm[9], out[9];
    if (frame_data.image) {
        const auto r = SkRect::Make(frame_data.image->bounds());
        bounds[0] = r.fLeft; bounds[1] = r.fTop; bounds[2] = r.fRight; bounds[3] = r.fBottom;
    }
    frame_data.matrix.get9(fm);
    skia_rs_skottie_layers_footage_image_matrix(
            frame_data.image != nullptr, bounds, dest_size.width(), dest_size.height(),
            static_cast<int32_t>(frame_data.scaling), fm, out);
    return mat3_from_f32(out);
}

} // namespace

const AnimationBuilder::FootageAssetInfo*
AnimationBuilder::loadFootageAsset(const skjson::ObjectValue& defaultJImage) const {
    const skjson::ObjectValue* jimage = &defaultJImage;
    const skjson::StringValue* slotID = defaultJImage["sid"];
    if (slotID) {
        if (!fSlotsRoot) {
            this->log(Logger::Level::kWarning, nullptr,
                      "Slotid found but no slots were found in the json. Using default asset.");
        } else if (const skjson::ObjectValue* slot = (*fSlotsRoot)[slotID->begin()]) {
            jimage = (*slot)["p"];
        } else {
            this->log(Logger::Level::kWarning, nullptr,
                      "Specified slotID not found in 'slots'. Using default asset.");
        }
    }

    const skjson::StringValue *name = (*jimage)["p"], *path = (*jimage)["u"], *id = (*jimage)["id"];
    if (!name || !path || !id) { return nullptr; }

    const SkString res_id(id->begin());
    if (auto* cached_info = fImageAssetCache.find(res_id)) { return cached_info; }

    auto asset = fResourceProvider->loadImageAsset(path->begin(), name->begin(), id->begin());
    if (!asset && !slotID) {
        this->log(Logger::Level::kError, nullptr, "Could not load image asset: %s/%s (id: '%s').",
                  path->begin(), name->begin(), id->begin());
        return nullptr;
    }
    if (slotID) {
        asset = fSlotManager->trackImageValue(SkString(slotID->begin()), std::move(asset));
    }
    const auto size = SkISize::Make(ParseDefault<int>((*jimage)["w"], 0),
                                    ParseDefault<int>((*jimage)["h"], 0));
    return fImageAssetCache.set(res_id, {std::move(asset), size});
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachFootageAsset(const skjson::ObjectValue& jimage,
                                                             LayerInfo* layer_info) const {
    const auto* info = this->loadFootageAsset(jimage);
    if (!info) { return nullptr; }
    SkASSERT(info->fAsset);

    auto image_node = sksg::Image::Make(nullptr);
    sk_sp<sksg::Matrix<SkMatrix>> image_transform;

    if ((fFlags & Animation::Builder::kDeferImageLoading) || info->fAsset->isMultiFrame()) {
        image_transform = sksg::Matrix<SkMatrix>::Make(SkMatrix::I());
        const bool multiframe = info->fAsset->isMultiFrame();
        const float bias = -layer_info->fInPoint, scale = 1.0f / fFrameRate;
        const SkISize sz = info->fSize;
        fCurrentAnimatorScope->push_back(make_fn_animator(
            [asset = info->fAsset, image_node, image_transform, sz, bias, scale, multiframe](float t) {
                if (!multiframe && image_node->getImage()) { return false; }
                auto fd = asset->getFrameData(skia_rs_skottie_layers_footage_time(t, bias, scale));
                const auto m = image_matrix(fd, sz);
                if (fd.image != image_node->getImage() ||
                    fd.sampling != image_node->getSamplingOptions() ||
                    m != image_transform->getMatrix()) {
                    image_node->setImage(std::move(fd.image));
                    image_node->setSamplingOptions(fd.sampling);
                    image_transform->setMatrix(m);
                    return true;
                }
                return false;
            }));
    } else {
        auto fd = info->fAsset->getFrameData(0);
        if (!fd.image) {
            this->log(Logger::Level::kError, nullptr, "Could not load single-frame image asset.");
            return nullptr;
        }
        if (const auto m = image_matrix(fd, info->fSize); !m.isIdentity()) {
            image_transform = sksg::Matrix<SkMatrix>::Make(m);
        }
        image_node->setImage(std::move(fd.image));
        image_node->setSamplingOptions(fd.sampling);
    }

    layer_info->fSize = SkSize::Make(info->fSize);
    return image_transform
        ? sksg::TransformEffect::Make(std::move(image_node), std::move(image_transform))
        : sk_sp<sksg::RenderNode>(std::move(image_node));
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachFootageLayer(const skjson::ObjectValue& jlayer,
                                                             LayerInfo* layer_info) const {
    const ScopedAssetRef footage_asset(this, jlayer);
    return footage_asset ? this->attachFootageAsset(*footage_asset, layer_info) : nullptr;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachNullLayer(const skjson::ObjectValue&, LayerInfo*) const {
    return nullptr;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachExternalPrecompLayer(
        const skjson::ObjectValue& jlayer, const LayerInfo& layer_info) const {
    if (!fPrecompInterceptor) { return nullptr; }
    const skjson::StringValue *id = jlayer["refId"], *nm = jlayer["nm"];
    if (!id || !nm) { return nullptr; }
    auto ext = fPrecompInterceptor->onLoadPrecomp(id->begin(), nm->begin(), layer_info.fSize);
    if (!ext) { return nullptr; }

    class SGAdapter final : public sksg::RenderNode {
    public:
        SG_ATTRIBUTE(T, float, fCurrentT)
        SGAdapter(sk_sp<ExternalLayer> e, SkSize sz) : fExternal(std::move(e)), fSize(sz) {}
    private:
        SkRect onRevalidate(sksg::InvalidationController*, const SkMatrix&) override {
            return SkRect::MakeSize(fSize);
        }
        void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
            const auto scope = ScopedRenderContext(canvas, ctx).setIsolation(
                    this->bounds(), canvas->getTotalMatrix(), true);
            fExternal->render(canvas, static_cast<double>(fCurrentT));
        }
        const RenderNode* onNodeAt(const SkPoint& pt) const override {
            SkASSERT(this->bounds().contains(pt.fX, pt.fY));
            return this;
        }
        const sk_sp<ExternalLayer> fExternal;
        const SkSize               fSize;
        float                      fCurrentT = 0;
    };

    auto sg = sk_make_sp<SGAdapter>(std::move(ext), layer_info.fSize);
    fCurrentAnimatorScope->push_back(make_fn_animator([sg, fps = fFrameRate](float t) {
        sg->setT(skia_rs_skottie_layers_external_precomp_time(t, fps));
        return true;
    }));
    return sg;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachPrecompLayer(const skjson::ObjectValue& jlayer,
                                                             LayerInfo* layer_info) const {
    struct TimeRemapper final : public AnimatablePropertyContainer {
        TimeRemapper(const skjson::ObjectValue& jtm, const AnimationBuilder* ab, float scale)
            : fScale(scale) { this->bind(*ab, jtm, fT); }
        void onSync() override {}
        const float fScale;
        ScalarValue fT = 0;
    };

    sk_sp<TimeRemapper> remapper;
    if (const skjson::ObjectValue* jtm = jlayer["tm"]) {
        remapper = sk_make_sp<TimeRemapper>(*jtm, this, fFrameRate);
    }

    const auto tm = skia_rs_skottie_layers_precomp_time_mapping(
            ParseDefault<float>(jlayer["st"], 0.0f),
            ParseDefault<float>(jlayer["sr"], 1.0f),
            remapper != nullptr);

    auto parse_size = [](const skjson::ObjectValue& jl) {
        return SkSize::Make(ParseDefault<float>(jl["w"], 0.0f), ParseDefault<float>(jl["h"], 0.0f));
    };
    layer_info->fSize = parse_size(jlayer);

    std::optional<AutoScope> local_scope;
    if (tm.requires_time_mapping) { local_scope.emplace(this); }

    auto precomp = this->attachExternalPrecompLayer(jlayer, *layer_info);
    if (!precomp) {
        if (const ScopedAssetRef asset(this, jlayer); asset) {
            if (layer_info->fSize.isEmpty()) { layer_info->fSize = parse_size(*asset); }
            AutoPropertyTracker apt(this, *asset, PropertyObserver::NodeType::COMPOSITION);
            precomp = CompositionBuilder(*this, layer_info->fSize, *asset).build(*this);
        }
    }

    if (tm.requires_time_mapping) {
        auto anims = local_scope->release();
        fCurrentAnimatorScope->push_back(make_fn_animator(
            [anims = std::move(anims), remapper = std::move(remapper),
             bias = tm.time_bias, scale = tm.time_scale](float t) {
                float rt = 0.0f, rs = 1.0f;
                if (remapper) { remapper->seek(t); rt = remapper->fT; rs = remapper->fScale; }
                t = skia_rs_skottie_layers_map_precomp_time(t, remapper != nullptr, rt, rs, bias, scale);
                bool changed = false;
                for (const auto& a : anims) { changed |= a->seek(t); }
                return changed;
            }));
    }
    return precomp;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachSolidLayer(const skjson::ObjectValue& jlayer,
                                                           LayerInfo* layer_info) const {
    layer_info->fSize = SkSize::Make(ParseDefault<float>(jlayer["sw"], 0.0f),
                                     ParseDefault<float>(jlayer["sh"], 0.0f));
    const skjson::StringValue* hex = jlayer["sc"];
    uint32_t color = 0;
    if (!hex || !skia_rs_skottie_layers_parse_solid_color(
            layer_info->fSize.width(), layer_info->fSize.height(),
            u8_ptr(hex->begin()), hex->size(), &color)) {
        this->log(Logger::Level::kError, &jlayer, "Could not parse solid layer.");
        return nullptr;
    }
    auto paint = sksg::Color::Make(color);
    paint->setAntiAlias(true);
    this->dispatchColorProperty(paint);
    return sksg::Draw::Make(sksg::Rect::Make(SkRect::MakeSize(layer_info->fSize)), std::move(paint));
}

namespace {

SkFontStyle FontStyle(const AnimationBuilder* abuilder, const char* style) {
    const auto p = skia_rs_skottie_layers_parse_font_style(u8_ptr(style), strlen(style));
    if (p.unknown_offset != std::numeric_limits<size_t>::max()) {
        SkAutoAsciiToLC lc(style);
        abuilder->log(Logger::Level::kWarning, nullptr,
                      "Unknown font style: %s.", lc.lc() + p.unknown_offset);
    }
    return SkFontStyle(p.weight, p.width, static_cast<SkFontStyle::Slant>(p.slant));
}

AnimationBuilder::FontInfo::VariationInstance ParseVariation(const skjson::ObjectValue* jvar) {
    AnimationBuilder::FontInfo::VariationInstance var;
    if (!jvar) { return var; }
    for (const auto& jaxis : *jvar) {
        const std::string_view key = jaxis.fKey.str();
        uint32_t tag = 0;
        if (const skjson::NumberValue* jval = jaxis.fValue;
            jval && skia_rs_skottie_layers_parse_variation_tag(u8_ptr(key.data()), key.size(), &tag)) {
            var.push_back({.axis = tag, .value = static_cast<float>(**jval)});
        }
    }
    return var;
}

} // namespace

bool AnimationBuilder::FontInfo::matches(const char family[], const char style[]) const {
    return skia_rs_skottie_layers_font_info_matches(
            u8_ptr(fFamily.c_str()), fFamily.size(), u8_ptr(fStyle.c_str()), fStyle.size(),
            u8_ptr(family), strlen(family), u8_ptr(style), strlen(style));
}

void AnimationBuilder::parseFonts(const skjson::ObjectValue* jfonts,
                                  const skjson::ArrayValue* jchars) {
    const skjson::ArrayValue* jlist =
        jfonts ? static_cast<const skjson::ArrayValue*>((*jfonts)["list"]) : nullptr;
    if (!jlist) { return; }

    for (const skjson::ObjectValue* jfont : *jlist) {
        if (!jfont) { continue; }
        const skjson::StringValue *jname = (*jfont)["fName"], *jfamily = (*jfont)["fFamily"],
                                  *jstyle = (*jfont)["fStyle"], *jpath = (*jfont)["fPath"];
        if (!jname || !jname->size() || !jfamily || !jfamily->size() || !jstyle) {
            this->log(Logger::Level::kError, jfont, "Invalid font.");
            continue;
        }
        fFonts.set(SkString(jname->begin(), jname->size()), {
            SkString(jfamily->begin(), jfamily->size()),
            SkString(jstyle->begin(), jstyle->size()),
            jpath ? SkString(jpath->begin(), jpath->size()) : SkString(),
            ParseDefault((*jfont)["ascent"], 0.0f),
            nullptr, CustomFont::Builder(), ParseVariation((*jfont)["fVariation"]),
        });
    }

    bool has_comp_glyphs = false;
    if (jchars) {
        for (const skjson::ObjectValue* jc : *jchars) {
            if (jc && ParseDefault<int>((*jc)["t"], 0) == 1) { has_comp_glyphs = true; break; }
        }
    }
    const bool prio_embedded = skia_rs_skottie_layers_prioritize_embedded_fonts(fFlags, has_comp_glyphs);
    if (jchars && prio_embedded && this->resolveEmbeddedTypefaces(*jchars)) { return; }
    if (this->resolveNativeTypefaces()) { return; }
    if (jchars && !prio_embedded) { this->resolveEmbeddedTypefaces(*jchars); }
}

bool AnimationBuilder::resolveNativeTypefaces() {
    bool has_unresolved = false;
    fFonts.foreach([&](const SkString& name, FontInfo* fi) {
        SkASSERT(fi);
        if (fi->fTypeface) { return; }
        fi->fTypeface = fResourceProvider->loadTypeface(name.c_str(), fi->fPath.c_str());
        if (!fi->fTypeface && fFontMgr) {
            fi->fTypeface = fFontMgr->makeFromData(
                    fResourceProvider->loadFont(name.c_str(), fi->fPath.c_str()));
        }
        if (!fi->fTypeface && fFontMgr) {
            fi->fTypeface = fFontMgr->matchFamilyStyle(fi->fFamily.c_str(), FontStyle(this, fi->fStyle.c_str()));
            if (!fi->fTypeface) {
                this->log(Logger::Level::kError, nullptr, "Could not create typeface for %s|%s.",
                          fi->fFamily.c_str(), fi->fStyle.c_str());
                fi->fTypeface = fFontMgr->legacyMakeTypeface(nullptr, FontStyle(this, fi->fStyle.c_str()));
                has_unresolved |= !fi->fTypeface;
            }
        }
        if (!fi->fTypeface && !fFontMgr) {
            this->log(Logger::Level::kError, nullptr,
                      "Could not load typeface for %s|%s because no SkFontMgr provided.",
                      fi->fFamily.c_str(), fi->fStyle.c_str());
        }
        if (fi->fTypeface && !fi->fVariation.empty()) {
            if (auto tf = fi->fTypeface->makeClone(SkFontArguments().setVariationDesignPosition({
                    .coordinates = fi->fVariation.data(),
                    .coordinateCount = SkToInt(fi->fVariation.size()),
                }))) {
                fi->fTypeface = std::move(tf);
            }
        }
    });
    return !has_unresolved;
}

bool AnimationBuilder::resolveEmbeddedTypefaces(const skjson::ArrayValue& jchars) {
    FontInfo* current_font = nullptr;
    for (const skjson::ObjectValue* jchar : jchars) {
        if (!jchar) { continue; }
        const skjson::StringValue *jfamily = (*jchar)["fFamily"], *jstyle = (*jchar)["style"];
        if (!jfamily || !jstyle) {
            this->log(Logger::Level::kError, jchar, "Invalid glyph.");
            continue;
        }
        const char *family = jfamily->begin(), *style = jstyle->begin();
        if (!current_font || !current_font->matches(family, style)) {
            current_font = nullptr;
            fFonts.foreach([&](const SkString&, FontInfo* fi) {
                if (fi->matches(family, style)) { current_font = fi; }
            });
            if (!current_font) {
                this->log(Logger::Level::kError, nullptr, "Font not found (%s, %s).", family, style);
                continue;
            }
        }
        if (!current_font->fCustomFontBuilder.parseGlyph(this, *jchar)) {
            this->log(Logger::Level::kError, jchar, "Invalid glyph.");
        }
    }

    bool has_unresolved = false;
    std::vector<std::unique_ptr<CustomFont>> custom_fonts;
    fFonts.foreach([&](const SkString&, FontInfo* fi) {
        if (fi->fTypeface) { return; }
        auto font = fi->fCustomFontBuilder.detach();
        fi->fTypeface = font->typeface();
        if (font->glyphCompCount() > 0) { custom_fonts.push_back(std::move(font)); }
        has_unresolved |= !fi->fTypeface;
    });
    if (!custom_fonts.empty()) {
        custom_fonts.shrink_to_fit();
        fCustomGlyphMapper = sk_make_sp<CustomFont::GlyphCompMapper>(std::move(custom_fonts));
    }
    return !has_unresolved;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachTextLayer(const skjson::ObjectValue& jlayer,
                                                          LayerInfo*) const {
    return this->attachDiscardableAdapter<TextAdapter>(
            jlayer, this, fFontMgr, fCustomGlyphMapper, fLogger, fShapingFactory);
}

const AnimationBuilder::FontInfo* AnimationBuilder::findFont(const SkString& font_name) const {
    return fFonts.find(font_name);
}

// ============================================================================
// 7–18. ShapeLayer & Modifiers
// ============================================================================

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachEllipseGeometry(const skjson::ObjectValue& jellipse,
                                                              const AnimationBuilder* abuilder) {
    struct S { Vec2Value size = {0, 0}, pos = {0, 0}; };
    return attach_fn_adapter(*abuilder, sksg::RRect::Make(), S{},
        [&](auto& a, const auto& n, S& s) {
            const uint8_t dir = skia_rs_skottie_layers_shape_direction(ParseDefault(jellipse["d"], -1));
            n->setDirection(dir == 1 ? SkPathDirection::kCCW : SkPathDirection::kCW);
            n->setInitialPointIndex(1);
            a.bind(*abuilder, jellipse["s"], s.size);
            a.bind(*abuilder, jellipse["p"], s.pos);
        },
        [](const auto& n, const S& s) {
            const float left = s.pos.x - s.size.x / 2.0f;
            const float top  = s.pos.y - s.size.y / 2.0f;
            n->setRRect(SkRRect::MakeOval(SkRect::MakeLTRB(left, top, left + s.size.x, top + s.size.y)));
        });
}

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachRRectGeometry(const skjson::ObjectValue& jrect,
                                                            const AnimationBuilder* abuilder) {
    struct S { Vec2Value size = {0, 0}, pos = {0, 0}; ScalarValue roundness = 0; };
    return attach_fn_adapter(*abuilder, sksg::RRect::Make(), S{},
        [&](auto& a, const auto& n, S& s) {
            const uint8_t dir = skia_rs_skottie_layers_shape_direction(ParseDefault(jrect["d"], -1));
            n->setDirection(dir == 1 ? SkPathDirection::kCCW : SkPathDirection::kCW);
            n->setInitialPointIndex(2);
            a.bind(*abuilder, jrect["s"], s.size);
            a.bind(*abuilder, jrect["p"], s.pos);
            a.bind(*abuilder, jrect["r"], s.roundness);
        },
        [](const auto& n, const S& s) {
            const float left = s.pos.x - s.size.x / 2.0f;
            const float top  = s.pos.y - s.size.y / 2.0f;
            n->setRRect(SkRRect::MakeRectXY(SkRect::MakeLTRB(left, top, left + s.size.x, top + s.size.y),
                                            s.roundness, s.roundness));
        });
}

namespace {

sk_sp<sksg::PaintNode> attach_fill_or_stroke(const skjson::ObjectValue& jpaint,
                                             const AnimationBuilder* abuilder,
                                             sk_sp<sksg::PaintNode> paint_node,
                                             sk_sp<AnimatablePropertyContainer> gradient,
                                             bool is_stroke) {
    struct S {
        bool is_color = false;
        ColorValue color = {};
        ScalarValue opacity = 100, stroke_width = 1;
    };
    const bool is_color = !gradient;
    return attach_fn_adapter(*abuilder, std::move(paint_node), S{is_color},
        [&](auto& a, const auto& n, S& s) {
            a.attachDiscardableAdapter(std::move(gradient));
            a.bind(*abuilder, jpaint["o"], s.opacity);
            n->setAntiAlias(true);
            if (is_stroke) {
                a.bind(*abuilder, jpaint["w"], s.stroke_width);
                n->setStyle(SkPaint::kStroke_Style);
                n->setStrokeMiter(ParseDefault<SkScalar>(jpaint["ml"], 4.0f));
                n->setStrokeJoin(kPaintJoins[skia_rs_skottie_layers_stroke_join(ParseDefault<size_t>(jpaint["lj"], 1))]);
                n->setStrokeCap(kPaintCaps[skia_rs_skottie_layers_stroke_cap(ParseDefault<size_t>(jpaint["lc"], 1))]);
            }
            if (s.is_color) { a.bind(*abuilder, jpaint["c"], s.color); }
        },
        [](const auto& n, const S& s) {
            n->setOpacity(s.opacity * 0.01f);
            n->setStrokeWidth(s.stroke_width);
            if (s.is_color) { static_cast<sksg::Color*>(n.get())->setColor(s.color); }
        });
}

sk_sp<AnimatablePropertyContainer> make_gradient_adapter(const skjson::ObjectValue& jgrad,
                                                         const AnimationBuilder& abuilder,
                                                         sk_sp<sksg::Gradient>* out_node) {
    const skjson::ObjectValue* jstops = jgrad["g"];
    const int stop_count = jstops ? ParseDefault<int>((*jstops)["p"], -1) : -1;
    if (stop_count < 0) { return nullptr; }

    const bool is_linear = ParseDefault<int>(jgrad["t"], 1) == 1;
    sk_sp<sksg::Gradient> node = is_linear
        ? sk_sp<sksg::Gradient>(sksg::LinearGradient::Make())
        : sk_sp<sksg::Gradient>(sksg::RadialGradient::Make());

    struct S {
        bool is_linear = true;
        size_t stop_count = 0;
        VectorValue stops = {};
        Vec2Value start_pt = {0, 0}, end_pt = {0, 0};
        float hl_len = 0, hl_angle = 0;
    };
    auto sync = [](const sk_sp<sksg::Gradient>& n, const S& s) {
        if (s.is_linear) {
            auto* g = static_cast<sksg::LinearGradient*>(n.get());
            g->setStartPoint({s.start_pt.x, s.start_pt.y});
            g->setEndPoint({s.end_pt.x, s.end_pt.y});
        } else {
            const auto rg = skia_rs_skottie_layers_radial_gradient_geom(
                    s.start_pt.x, s.start_pt.y, s.end_pt.x, s.end_pt.y, s.hl_len, s.hl_angle);
            auto* g = static_cast<sksg::RadialGradient*>(n.get());
            g->setStartCenter({rg.focal_x, rg.focal_y});
            g->setEndCenter({rg.end_center_x, rg.end_center_y});
            g->setStartRadius(0);
            g->setEndRadius(rg.end_radius);
        }
        std::vector<sksg::Gradient::ColorStop> stops;
        auto recv = [](void* ctx, const FfiGradientColorStop* p, size_t cnt) {
            const auto* cs = reinterpret_cast<const sksg::Gradient::ColorStop*>(p);
            static_cast<std::vector<sksg::Gradient::ColorStop>*>(ctx)->assign(cs, cs + cnt);
        };
        if (!skia_rs_skottie_layers_resolve_gradient_stops(
                s.stops.data(), s.stops.size(), s.stop_count, recv, &stops)) {
            if (!s.stops.empty()) { SkDebugf("!! Invalid gradient stop array size: %zu\n", s.stops.size()); }
            return;
        }
        stops.shrink_to_fit();
        n->setColorStops(std::move(stops));
    };
    auto adapter = sk_make_sp<FnAdapter<sksg::Gradient, S, decltype(sync)>>(
        node, S{is_linear, SkToSizeT(stop_count)},
        [&](auto& a, const auto&, S& s) {
            a.bind(abuilder, jgrad["s"], s.start_pt);
            a.bind(abuilder, jgrad["e"], s.end_pt);
            a.bind(abuilder, jgrad["h"], s.hl_len);
            a.bind(abuilder, jgrad["a"], s.hl_angle);
            a.bind(abuilder, (*jstops)["k"], s.stops);
        }, std::move(sync));
    *out_node = std::move(node);
    return adapter;
}

class PuckerBloatEffect final : public sksg::GeometryEffect {
public:
    explicit PuckerBloatEffect(sk_sp<sksg::GeometryNode> geo) : INHERITED({std::move(geo)}) {}
    SG_ATTRIBUTE(Amount, float, fAmount)
private:
    SkPath onRevalidateEffect(const sk_sp<GeometryNode>& geo, const SkMatrix&) override {
        const auto input = geo->asPath();
        if (SkScalarNearlyZero(fAmount)) { return input; }
        const auto b = input.computeTightBounds();
        skia_private::STArray<64, FfiPuckerPathVerb, true> verbs;
        SkPath::Iter iter(input, true);
        while (auto rec = iter.next()) {
            FfiPuckerPathVerb v{};
            v.verb = static_cast<uint8_t>(rec->fVerb);
            const size_t n = std::min<size_t>(rec->fPoints.size(), 4);
            for (size_t i = 0; i < n; ++i) {
                v.pts[2 * i] = rec->fPoints[i].fX;
                v.pts[2 * i + 1] = rec->fPoints[i].fY;
            }
            verbs.push_back(v);
        }
        SkPathBuilder pb;
        auto apply = [](void* ctx, const FfiPuckerOutCmd* cmds, size_t cnt) {
            auto* p = static_cast<SkPathBuilder*>(ctx);
            for (size_t i = 0; i < cnt; ++i) {
                const auto& c = cmds[i];
                if (c.cmd == 0) { p->moveTo(c.p0[0], c.p0[1]); }
                else if (c.cmd == 1) { p->cubicTo(c.p0[0], c.p0[1], c.p1[0], c.p1[1], c.p2[0], c.p2[1]); }
                else if (c.cmd == 2) { p->close(); }
            }
        };
        skia_rs_skottie_layers_pucker_bloat_transform(
                fAmount, b.centerX(), b.centerY(), verbs.data(), verbs.size(), apply, &pb);
        return pb.detach();
    }
    float fAmount = 0;
    using INHERITED = sksg::GeometryEffect;
};

class RepeaterRenderNode final : public sksg::CustomRenderNode {
public:
    RepeaterRenderNode(std::vector<sk_sp<RenderNode>>&& children, uint8_t mode)
        : INHERITED(std::move(children)), fMode(mode) {}
    SG_ATTRIBUTE(Count       , size_t, fCount       )
    SG_ATTRIBUTE(Offset      , float , fOffset      )
    SG_ATTRIBUTE(AnchorPoint , SkV2  , fAnchorPoint )
    SG_ATTRIBUTE(Position    , SkV2  , fPosition    )
    SG_ATTRIBUTE(Scale       , SkV2  , fScale       )
    SG_ATTRIBUTE(Rotation    , float , fRotation    )
    SG_ATTRIBUTE(StartOpacity, float , fStartOpacity)
    SG_ATTRIBUTE(EndOpacity  , float , fEndOpacity  )
private:
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    SkMatrix instanceTransform(size_t i) const {
        float m[9];
        skia_rs_skottie_layers_repeater_instance_matrix(
                fOffset, fAnchorPoint.x, fAnchorPoint.y, fPosition.x, fPosition.y,
                fScale.x, fScale.y, fRotation, i, m);
        return mat3_from_f32(m);
    }
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        fChildrenBounds = SkRect::MakeEmpty();
        for (const auto& c : this->children()) { fChildrenBounds.join(c->revalidate(ic, ctm)); }
        auto bounds = SkRect::MakeEmpty();
        for (size_t i = 0; i < fCount; ++i) { bounds.join(this->instanceTransform(i).mapRect(fChildrenBounds)); }
        return bounds;
    }
    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        for (size_t i = 0; i < fCount; ++i) {
            const auto step = skia_rs_skottie_layers_repeater_render_step(
                    fCount, fMode, fStartOpacity, fEndOpacity, i);
            if (step.opacity <= 0) { continue; }
            SkAutoCanvasRestore acr(canvas, true);
            canvas->concat(this->instanceTransform(step.render_index));
            const auto& children = this->children();
            const auto local_ctx = ScopedRenderContext(canvas, ctx)
                .modulateOpacity(step.opacity)
                .setIsolation(fChildrenBounds, canvas->getTotalMatrix(), children.size() > 1);
            for (const auto& c : children) { c->render(canvas, local_ctx); }
        }
    }
    const uint8_t fMode;
    SkRect fChildrenBounds = SkRect::MakeEmpty();
    size_t fCount = 0;
    float  fOffset = 0, fRotation = 0, fStartOpacity = 1, fEndOpacity = 1;
    SkV2   fAnchorPoint = {0, 0}, fPosition = {0, 0}, fScale = {1, 1};
    using INHERITED = sksg::CustomRenderNode;
};

} // namespace

sk_sp<sksg::PaintNode> ShapeBuilder::AttachFill(const skjson::ObjectValue& jp, const AnimationBuilder* ab,
                                                sk_sp<sksg::PaintNode> n, sk_sp<AnimatablePropertyContainer> g) {
    return attach_fill_or_stroke(jp, ab, std::move(n), std::move(g), false);
}
sk_sp<sksg::PaintNode> ShapeBuilder::AttachStroke(const skjson::ObjectValue& jp, const AnimationBuilder* ab,
                                                  sk_sp<sksg::PaintNode> n, sk_sp<AnimatablePropertyContainer> g) {
    return attach_fill_or_stroke(jp, ab, std::move(n), std::move(g), true);
}
sk_sp<sksg::PaintNode> ShapeBuilder::AttachColorFill(const skjson::ObjectValue& jp, const AnimationBuilder* ab) {
    auto c = sksg::Color::Make(SK_ColorBLACK);
    auto p = AttachFill(jp, ab, c);
    ab->dispatchColorProperty(c);
    return p;
}
sk_sp<sksg::PaintNode> ShapeBuilder::AttachColorStroke(const skjson::ObjectValue& jp, const AnimationBuilder* ab) {
    auto c = sksg::Color::Make(SK_ColorBLACK);
    auto p = AttachStroke(jp, ab, c);
    ab->dispatchColorProperty(c);
    return p;
}
sk_sp<sksg::PaintNode> ShapeBuilder::AttachGradientFill(const skjson::ObjectValue& jg, const AnimationBuilder* ab) {
    sk_sp<sksg::Gradient> gn;
    auto a = make_gradient_adapter(jg, *ab, &gn);
    return a ? AttachFill(jg, ab, sksg::ShaderPaint::Make(std::move(gn)), std::move(a)) : nullptr;
}
sk_sp<sksg::PaintNode> ShapeBuilder::AttachGradientStroke(const skjson::ObjectValue& jg, const AnimationBuilder* ab) {
    sk_sp<sksg::Gradient> gn;
    auto a = make_gradient_adapter(jg, *ab, &gn);
    return a ? AttachStroke(jg, ab, sksg::ShaderPaint::Make(std::move(gn)), std::move(a)) : nullptr;
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AdjustStrokeGeometry(
        const skjson::ObjectValue& jstroke, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    const skjson::ArrayValue* jdash = jstroke["d"];
    if (jdash && jdash->size() > 1) {
        struct S { std::vector<ScalarValue> intervals = {}; ScalarValue offset = 0; };
        for (auto& g : geos) {
            g = attach_fn_adapter(*abuilder, sksg::DashEffect::Make(std::move(g)), S{},
                [&](auto& a, const auto&, S& s) {
                    const size_t ic = jdash->size() - 1;
                    s.intervals.resize(ic, 0);
                    for (size_t i = 0; i < jdash->size(); ++i) {
                        if (const skjson::ObjectValue* ji = (*jdash)[i]) {
                            a.bind(*abuilder, (*ji)["v"], i < ic ? &s.intervals[i] : &s.offset);
                        }
                    }
                },
                [](const auto& n, const S& s) { n->setPhase(s.offset); n->setIntervals(s.intervals); });
        }
    }
    return std::move(geos);
}

sk_sp<sksg::Merge> ShapeBuilder::MergeGeometry(std::vector<sk_sp<sksg::GeometryNode>>&& geos,
                                               sksg::Merge::Mode mode) {
    std::vector<sksg::Merge::Rec> recs;
    recs.reserve(geos.size());
    for (auto& g : geos) {
        recs.push_back({std::move(g), recs.empty() ? sksg::Merge::Mode::kMerge : mode});
    }
    return sksg::Merge::Make(std::move(recs));
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachMergeGeometryEffect(
        const skjson::ObjectValue& jmerge, const AnimationBuilder*,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    static constexpr sksg::Merge::Mode kModes[] = {
        sksg::Merge::Mode::kMerge, sksg::Merge::Mode::kUnion, sksg::Merge::Mode::kDifference,
        sksg::Merge::Mode::kIntersect, sksg::Merge::Mode::kXOR,
    };
    const auto mode = kModes[skia_rs_skottie_layers_merge_mode(ParseDefault<size_t>(jmerge["mm"], 1))];
    return {ShapeBuilder::MergeGeometry(std::move(geos), mode)};
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachOffsetGeometryEffect(
        const skjson::ObjectValue& joffset, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    struct S { ScalarValue amount = 0, miter = 0; };
    const auto join = kPaintJoins[skia_rs_skottie_layers_offset_join(ParseDefault<int>(joffset["lj"], 1))];
    for (auto& g : geos) {
        g = attach_fn_adapter(*abuilder, sksg::OffsetEffect::Make(std::move(g)), S{},
            [&](auto& a, const auto& n, S& s) {
                n->setJoin(join);
                a.bind(*abuilder, joffset["a"], s.amount);
                a.bind(*abuilder, joffset["ml"], s.miter);
            },
            [](const auto& n, const S& s) { n->setOffset(s.amount); n->setMiterLimit(s.miter); });
    }
    return std::move(geos);
}

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachPolystarGeometry(const skjson::ObjectValue& jstar,
                                                               const AnimationBuilder* abuilder) {
    uint8_t star_type = 0;
    if (!skia_rs_skottie_layers_polystar_type(ParseDefault<size_t>(jstar["sy"], 0), &star_type)) {
        abuilder->log(Logger::Level::kError, &jstar, "Unknown polystar type.");
        return nullptr;
    }
    struct S {
        uint8_t type = 0;
        Vec2Value pos = {0, 0};
        ScalarValue pts = 0, rot = 0, ir = 0, orad = 0, is = 0, os = 0;
    };
    return attach_fn_adapter(*abuilder, sksg::Path::Make(), S{star_type},
        [&](auto& a, const auto&, S& s) {
            a.bind(*abuilder, jstar["pt"], s.pts);  a.bind(*abuilder, jstar["p"], s.pos);
            a.bind(*abuilder, jstar["r"], s.rot);   a.bind(*abuilder, jstar["ir"], s.ir);
            a.bind(*abuilder, jstar["or"], s.orad); a.bind(*abuilder, jstar["is"], s.is);
            a.bind(*abuilder, jstar["os"], s.os);
        },
        [](const auto& n, const S& s) {
            SkPathBuilder poly;
            auto build = [](void* ctx, const float* xy, size_t cnt) {
                if (cnt == 0) { return; }
                auto* p = static_cast<SkPathBuilder*>(ctx);
                p->incReserve(static_cast<int>(cnt));
                p->moveTo(xy[0], xy[1]);
                for (size_t i = 1; i < cnt; ++i) { p->lineTo(xy[2 * i], xy[2 * i + 1]); }
                p->close();
            };
            skia_rs_skottie_layers_generate_polystar(
                    s.type, s.pts, s.pos.x, s.pos.y, s.rot, s.ir, s.orad, build, &poly);
            n->setPath(poly.detach());
        });
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachPuckerBloatGeometryEffect(
        const skjson::ObjectValue& jp, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    struct S { ScalarValue amount = 0; };
    for (auto& g : geos) {
        g = attach_fn_adapter(*abuilder, sk_make_sp<PuckerBloatEffect>(std::move(g)), S{},
            [&](auto& a, const auto&, S& s) { a.bind(*abuilder, jp["a"], s.amount); },
            [](const auto& n, const S& s) { n->setAmount(s.amount / 100.0f); });
    }
    return std::move(geos);
}

std::vector<sk_sp<sksg::RenderNode>> ShapeBuilder::AttachRepeaterDrawEffect(
        const skjson::ObjectValue& jrep, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::RenderNode>>&& draws) {
    const skjson::ObjectValue* jtr = jrep["tr"];
    if (!jtr) { return std::move(draws); }
    std::reverse(draws.begin(), draws.end());
    struct S {
        ScalarValue count = 0, offset = 0, rot = 0, so = 100, eo = 100;
        Vec2Value anchor = {0, 0}, pos = {0, 0}, scale = {100, 100};
    };
    const uint8_t mode = skia_rs_skottie_layers_repeater_mode(ParseDefault(jrep["m"], 1));
    auto node = attach_fn_adapter(*abuilder, sk_make_sp<RepeaterRenderNode>(std::move(draws), mode), S{},
        [&](auto& a, const auto&, S& s) {
            a.bind(*abuilder, jrep["c"], s.count);   a.bind(*abuilder, jrep["o"], s.offset);
            a.bind(*abuilder, (*jtr)["a"], s.anchor); a.bind(*abuilder, (*jtr)["p"], s.pos);
            a.bind(*abuilder, (*jtr)["s"], s.scale);  a.bind(*abuilder, (*jtr)["r"], s.rot);
            a.bind(*abuilder, (*jtr)["so"], s.so);    a.bind(*abuilder, (*jtr)["eo"], s.eo);
        },
        [](const auto& n, const S& s) {
            const auto p = skia_rs_skottie_layers_sync_repeater(
                    s.count, s.offset, s.anchor.x, s.anchor.y, s.pos.x, s.pos.y,
                    s.scale.x, s.scale.y, s.rot, s.so, s.eo);
            n->setCount(p.count); n->setOffset(p.offset);
            n->setAnchorPoint({p.anchor_point[0], p.anchor_point[1]});
            n->setPosition({p.position[0], p.position[1]});
            n->setScale({p.scale[0], p.scale[1]}); n->setRotation(p.rotation);
            n->setStartOpacity(p.start_opacity); n->setEndOpacity(p.end_opacity);
        });
    return {std::move(node)};
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachRoundGeometryEffect(
        const skjson::ObjectValue& jround, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    struct S { ScalarValue radius = 0; };
    for (auto& g : geos) {
        g = attach_fn_adapter(*abuilder, sksg::RoundEffect::Make(std::move(g)), S{},
            [&](auto& a, const auto&, S& s) { a.bind(*abuilder, jround["r"], s.radius); },
            [](const auto& n, const S& s) { n->setRadius(s.radius); });
    }
    return std::move(geos);
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachTrimGeometryEffect(
        const skjson::ObjectValue& jtrim, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    const uint8_t mode = skia_rs_skottie_layers_trim_mode(ParseDefault<size_t>(jtrim["m"], 1));
    std::vector<sk_sp<sksg::GeometryNode>> inputs;
    if (mode == 1) { inputs.push_back(ShapeBuilder::MergeGeometry(std::move(geos), sksg::Merge::Mode::kMerge)); }
    else { inputs = std::move(geos); }

    struct S { ScalarValue start = 0, end = 100, offset = 0; };
    for (auto& g : inputs) {
        g = attach_fn_adapter(*abuilder, sksg::TrimEffect::Make(std::move(g)), S{},
            [&](auto& a, const auto&, S& s) {
                a.bind(*abuilder, jtrim["s"], &s.start);
                a.bind(*abuilder, jtrim["e"], &s.end);
                a.bind(*abuilder, jtrim["o"], &s.offset);
            },
            [](const auto& n, const S& s) {
                const auto tp = skia_rs_skottie_layers_trim_params(s.start, s.end, s.offset);
                n->setStart(tp.start_t); n->setStop(tp.stop_t);
                n->setMode(tp.inverted ? SkTrimPathEffect::Mode::kInverted : SkTrimPathEffect::Mode::kNormal);
            });
    }
    return inputs;
}

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachPathGeometry(const skjson::ObjectValue& jpath,
                                                           const AnimationBuilder* abuilder) {
    return abuilder->attachPath(jpath["ks"]);
}

namespace {

using GeoAttacherT       = sk_sp<sksg::GeometryNode> (*)(const skjson::ObjectValue&, const AnimationBuilder*);
using GeoEffectAttacherT = std::vector<sk_sp<sksg::GeometryNode>> (*)(
    const skjson::ObjectValue&, const AnimationBuilder*, std::vector<sk_sp<sksg::GeometryNode>>&&);
using PaintAttacherT     = sk_sp<sksg::PaintNode> (*)(const skjson::ObjectValue&, const AnimationBuilder*);
using DrawEffectAttacherT = std::vector<sk_sp<sksg::RenderNode>> (*)(
    const skjson::ObjectValue&, const AnimationBuilder*, std::vector<sk_sp<sksg::RenderNode>>&&);

static constexpr GeoAttacherT kGeoAttachers[] = {
    ShapeBuilder::AttachPathGeometry, ShapeBuilder::AttachRRectGeometry,
    ShapeBuilder::AttachEllipseGeometry, ShapeBuilder::AttachPolystarGeometry,
};
static constexpr GeoEffectAttacherT kGeoEffectAttachers[] = {
    ShapeBuilder::AttachMergeGeometryEffect, ShapeBuilder::AttachTrimGeometryEffect,
    ShapeBuilder::AttachRoundGeometryEffect, ShapeBuilder::AttachOffsetGeometryEffect,
    ShapeBuilder::AttachPuckerBloatGeometryEffect,
};
static constexpr PaintAttacherT kPaintAttachers[] = {
    ShapeBuilder::AttachColorFill, ShapeBuilder::AttachColorStroke,
    ShapeBuilder::AttachGradientFill, ShapeBuilder::AttachGradientStroke,
};
static constexpr GeoEffectAttacherT kPaintGeoAdjusters[] = {
    nullptr, ShapeBuilder::AdjustStrokeGeometry, nullptr, ShapeBuilder::AdjustStrokeGeometry,
};
static constexpr DrawEffectAttacherT kDrawEffectAttachers[] = {
    ShapeBuilder::AttachRepeaterDrawEffect,
};

struct GeometryEffectRec {
    const skjson::ObjectValue& fJson;
    GeoEffectAttacherT         fAttach;
};

} // namespace

struct AnimationBuilder::AttachShapeContext {
    std::vector<sk_sp<sksg::GeometryNode>>* fGeometryStack;
    std::vector<GeometryEffectRec>*         fGeometryEffectStack;
    size_t                                  fCommittedAnimators;
};

sk_sp<sksg::RenderNode> AnimationBuilder::attachShape(const skjson::ArrayValue* jshape,
                                                      AttachShapeContext* ctx,
                                                      bool suppress_draws) const {
    if (!jshape) { return nullptr; }
    SkDEBUGCODE(const auto init_effects = ctx->fGeometryEffectStack->size();)
    const skjson::ObjectValue* jtransform = nullptr;

    struct ShapeRec { const skjson::ObjectValue& fJson; ShapeDispatchInfo fInfo; bool fSuppressed; };
    std::vector<ShapeRec> recs;
    for (size_t i = 0; i < jshape->size(); ++i) {
        const skjson::ObjectValue* shape = (*jshape)[jshape->size() - 1 - i];
        if (!shape) { continue; }
        const skjson::StringValue* type = (*shape)["ty"];
        const ShapeDispatchInfo info = type
            ? skia_rs_skottie_layers_find_shape_info(u8_ptr(type->begin()), type->size())
            : ShapeDispatchInfo{};
        if (!info.found) { this->log(Logger::Level::kError, &(*shape)["ty"], "Unknown shape."); continue; }
        if (ParseDefault<bool>((*shape)["hd"], false)) { continue; }

        recs.push_back({*shape, info, suppress_draws});
        suppress_draws |= (info.flags & 0x01) != 0;
        if (info.kind == 4) { jtransform = shape; }
        else if (info.kind == 1) { ctx->fGeometryEffectStack->push_back({*shape, kGeoEffectAttachers[info.attacher_index]}); }
    }

    std::vector<sk_sp<sksg::GeometryNode>> geos;
    std::vector<sk_sp<sksg::RenderNode>>   draws;
    auto add_draw = [this, &draws](sk_sp<sksg::RenderNode> d, const ShapeRec& r) {
        draws.push_back(this->attachBlendMode(r.fJson, std::move(d)));
    };

    for (auto rec = recs.rbegin(); rec != recs.rend(); ++rec) {
        const AutoPropertyTracker apt(this, rec->fJson, PropertyObserver::NodeType::OTHER);
        switch (rec->fInfo.kind) {
        case 0:
            if (auto g = kGeoAttachers[rec->fInfo.attacher_index](rec->fJson, this)) { geos.push_back(std::move(g)); }
            break;
        case 1:
            if (!geos.empty()) { geos = kGeoEffectAttachers[rec->fInfo.attacher_index](rec->fJson, this, std::move(geos)); }
            ctx->fGeometryEffectStack->pop_back();
            break;
        case 3: {
            AttachShapeContext sub{&geos, ctx->fGeometryEffectStack, ctx->fCommittedAnimators};
            if (auto sg = this->attachShape(rec->fJson["it"], &sub, rec->fSuppressed)) {
                add_draw(std::move(sg), *rec);
                ctx->fCommittedAnimators = sub.fCommittedAnimators;
            }
        } break;
        case 2: {
            auto paint = kPaintAttachers[rec->fInfo.attacher_index](rec->fJson, this);
            if (!paint || geos.empty() || rec->fSuppressed) { break; }
            auto draw_geos = geos;
            for (auto it = ctx->fGeometryEffectStack->rbegin(); it != ctx->fGeometryEffectStack->rend(); ++it) {
                draw_geos = it->fAttach(it->fJson, this, std::move(draw_geos));
            }
            if (auto adj = kPaintGeoAdjusters[rec->fInfo.attacher_index]) {
                draw_geos = adj(rec->fJson, this, std::move(draw_geos));
            }
            auto geo = draw_geos.size() > 1
                ? ShapeBuilder::MergeGeometry(std::move(draw_geos), sksg::Merge::Mode::kMerge)
                : draw_geos[0];
            static constexpr SkPathFillType kFT[] = {SkPathFillType::kWinding, SkPathFillType::kEvenOdd};
            const auto ft = kFT[skia_rs_skottie_layers_fill_type(ParseDefault<size_t>(rec->fJson["r"], 1))];
            if (ft != SkPathFillType::kDefault) { geo = sksg::FillTypeOverride::Make(std::move(geo), ft); }
            add_draw(sksg::Draw::Make(std::move(geo), std::move(paint)), *rec);
            ctx->fCommittedAnimators = fCurrentAnimatorScope->size();
        } break;
        case 5:
            if (!draws.empty()) {
                draws = kDrawEffectAttachers[rec->fInfo.attacher_index](rec->fJson, this, std::move(draws));
                ctx->fCommittedAnimators = fCurrentAnimatorScope->size();
            }
            break;
        default: break;
        }
    }
    SkASSERT(ctx->fGeometryEffectStack->size() == init_effects);

    sk_sp<sksg::RenderNode> wrapper;
    if (draws.size() == 1) { wrapper = std::move(draws.front()); }
    else if (!draws.empty()) {
        std::reverse(draws.begin(), draws.end());
        draws.shrink_to_fit();
        wrapper = sksg::Group::Make(std::move(draws));
    }

    sk_sp<sksg::Transform> xform;
    if (jtransform) {
        const AutoPropertyTracker apt(this, *jtransform, PropertyObserver::NodeType::OTHER);
        AutoScope ascope(this);
        if ((xform = this->attachMatrix2D(*jtransform, nullptr))) {
            wrapper = sksg::TransformEffect::Make(std::move(wrapper), xform);
        }
        wrapper = this->attachOpacity(*jtransform, std::move(wrapper));
        auto local = ascope.release();
        fCurrentAnimatorScope->insert(fCurrentAnimatorScope->begin() + ctx->fCommittedAnimators,
                                      std::make_move_iterator(local.begin()),
                                      std::make_move_iterator(local.end()));
        ctx->fCommittedAnimators += local.size();
    }
    for (auto& g : geos) {
        ctx->fGeometryStack->push_back(xform ? sksg::GeometryTransform::Make(std::move(g), xform) : std::move(g));
    }
    return wrapper;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachShapeLayer(const skjson::ObjectValue& layer, LayerInfo*) const {
    std::vector<sk_sp<sksg::GeometryNode>> geos;
    std::vector<GeometryEffectRec> effects;
    AttachShapeContext ctx{&geos, &effects, fCurrentAnimatorScope->size()};
    auto node = this->attachShape(layer["shapes"], &ctx);
    SkASSERT(ctx.fCommittedAnimators <= fCurrentAnimatorScope->size());
    fCurrentAnimatorScope->resize(ctx.fCommittedAnimators);
    return node;
}

// ============================================================================
// 19–23. Text Engine: Font, RangeSelector, TextAnimator, TextAdapter, TextValue
// ============================================================================

bool CustomFont::Builder::parseGlyph(const AnimationBuilder* abuilder, const skjson::ObjectValue& jchar) {
    const skjson::StringValue* jch = jchar["ch"];
    const skjson::ObjectValue* jdata = jchar["data"];
    SkGlyphID gid = 0;
    if (!jch || !jdata || !skia_rs_skottie_layers_parse_glyph_codepoint(u8_ptr(jch->begin()), jch->size(), &gid)) {
        return false;
    }
    const float adv = skia_rs_skottie_layers_normalize_glyph_advance(ParseDefault(jchar["w"], 0.0f));
    SkSize gsz;
    if (auto comp = ParseGlyphComp(abuilder, *jdata, &gsz)) {
        fCustomBuilder.setGlyph(gid, adv, SkPath::Rect(SkRect::MakeLTRB(0, -gsz.fHeight, gsz.fWidth, 0)));
        fGlyphComps.set(gid, std::move(comp));
        return true;
    }
    SkPath path;
    if (!ParseGlyphPath(abuilder, *jdata, &path)) { return false; }
    fCustomBuilder.setGlyph(gid, adv, path.makeTransform(SkMatrix::Scale(0.01f, 0.01f)));
    return true;
}

bool CustomFont::Builder::ParseGlyphPath(const AnimationBuilder* abuilder,
                                         const skjson::ObjectValue& jdata, SkPath* path) {
    const skjson::ArrayValue* jshapes = jdata["shapes"];
    if (!jshapes) { return true; }
    SkPathBuilder pb;
    for (const skjson::ObjectValue* jgrp : *jshapes) {
        const skjson::ArrayValue* jit = jgrp ? static_cast<const skjson::ArrayValue*>((*jgrp)["it"]) : nullptr;
        if (!jit) { return false; }
        for (const skjson::ObjectValue* jshape : *jit) {
            if (!jshape) { return false; }
            AnimationBuilder::AutoScope ascope(abuilder);
            auto pn = abuilder->attachPath((*jshape)["ks"]);
            if (!pn || !ascope.release().empty()) { return false; }
            pb.addPath(pn->getPath());
        }
    }
    *path = pb.detach();
    return true;
}

sk_sp<sksg::RenderNode> CustomFont::Builder::ParseGlyphComp(const AnimationBuilder* abuilder,
                                                            const skjson::ObjectValue& jdata,
                                                            SkSize* glyph_size) {
    LayerInfo linfo{ParseDefault<SkString>(jdata["nm"], SkString()), {0, 0},
                    ParseDefault<float>(jdata["ip"], 0.0f), ParseDefault<float>(jdata["op"], 0.0f)};
    if (!skia_rs_skottie_layers_is_comp_glyph(linfo.fInPoint, linfo.fOutPoint)) { return nullptr; }
    (void)abuilder->attachPrecompLayer(jdata, &linfo);
    float sz[2], ltrb[4];
    skia_rs_skottie_layers_glyph_comp_bounds(linfo.fSize.fWidth, linfo.fSize.fHeight, sz, ltrb);
    *glyph_size = {sz[0], sz[1]};
    sk_sp<sksg::Transform> xform = sksg::Matrix<SkMatrix>::Make(SkMatrix::Scale(0.01f, 0.01f));
    if (const skjson::ObjectValue* jtr = jdata["ks"]) {
        xform = abuilder->attachMatrix2D(*jtr, std::move(xform));
    }
    return sksg::TransformEffect::Make(abuilder->attachPrecompLayer(jdata, &linfo), std::move(xform));
}

std::unique_ptr<CustomFont> CustomFont::Builder::detach() {
    return std::unique_ptr<CustomFont>(new CustomFont(std::move(fGlyphComps), fCustomBuilder.detach()));
}
CustomFont::CustomFont(GlyphCompMap&& gc, sk_sp<SkTypeface> tf) : fGlyphComps(std::move(gc)), fTypeface(std::move(tf)) {}
CustomFont::~CustomFont() = default;

sk_sp<sksg::RenderNode> CustomFont::GlyphCompMapper::getGlyphComp(const SkTypeface* tf, SkGlyphID gid) const {
    for (const auto& f : fFonts) {
        if (f->typeface().get() == tf) {
            auto* n = f->fGlyphComps.find(gid);
            return n ? *n : nullptr;
        }
    }
    return nullptr;
}

sk_sp<RangeSelector> RangeSelector::Make(const skjson::ObjectValue* jrange,
                                         const AnimationBuilder* abuilder,
                                         AnimatablePropertyContainer* acontainer) {
    if (!jrange) { return nullptr; }
    if (const int type = ParseDefault<int>((*jrange)["t"], 0); type != 0) {
        abuilder->log(Logger::Level::kWarning, nullptr, "Ignoring unsupported selector type '%d'", type);
        return nullptr;
    }
    auto parse_enum = [abuilder](auto&& arr, const skjson::Value& jv, const char* name) {
        const int idx = ParseDefault<int>(jv, 1);
        bool warn = false;
        const size_t pos = skia_rs_skottie_layers_parse_range_enum(idx, std::size(arr), &warn);
        if (warn) { abuilder->log(Logger::Level::kWarning, nullptr, "Ignoring unknown range selector %s '%d'", name, idx); }
        return arr[pos];
    };
    static constexpr Units  kU[]  = {Units::kPercentage, Units::kIndex};
    static constexpr Domain kD[]  = {Domain::kChars, Domain::kCharsExcludingSpaces, Domain::kWords, Domain::kLines};
    static constexpr Mode   kM[]  = {Mode::kAdd};
    static constexpr Shape  kSh[] = {Shape::kSquare, Shape::kRampUp, Shape::kRampDown,
                                     Shape::kTriangle, Shape::kRound, Shape::kSmooth};
    auto sel = sk_sp<RangeSelector>(new RangeSelector(
            parse_enum(kU, (*jrange)["r"], "units"), parse_enum(kD, (*jrange)["b"], "domain"),
            parse_enum(kM, (*jrange)["m"], "mode"),  parse_enum(kSh, (*jrange)["sh"], "shape"),
            SkToBool(ParseDefault((*jrange)["rn"], 0))));
    acontainer->bind(*abuilder, (*jrange)["s" ], &sel->fStart);
    acontainer->bind(*abuilder, (*jrange)["e" ], &sel->fEnd);
    acontainer->bind(*abuilder, (*jrange)["o" ], &sel->fOffset);
    acontainer->bind(*abuilder, (*jrange)["a" ], &sel->fAmount);
    acontainer->bind(*abuilder, (*jrange)["ne"], &sel->fEaseLo);
    acontainer->bind(*abuilder, (*jrange)["xe"], &sel->fEaseHi);
    if (sel->fShape == Shape::kSquare) { acontainer->bind(*abuilder, (*jrange)["sm"], &sel->fSmoothness); }
    return sel;
}

RangeSelector::RangeSelector(Units u, Domain d, Mode m, Shape sh, bool ro)
    : fUnits(u), fDomain(d), fMode(m), fShape(sh), fRandomizeOrder(ro) {
    skia_rs_skottie_layers_range_unit_defaults(static_cast<uint8_t>(fUnits), &fStart, &fEnd, &fOffset);
}

std::tuple<float, float> RangeSelector::resolve(size_t len) const {
    float r0 = 0, r1 = 0;
    skia_rs_skottie_layers_resolve_range(static_cast<uint8_t>(fUnits), fStart, fEnd, fOffset, len, &r0, &r1);
    return {r0, r1};
}

void RangeSelector::updateDomainMap(const TextAnimator::DomainMaps& maps, size_t fragment_count) {
    switch (fDomain) {
        case Domain::kChars:                fMap = nullptr; break;
        case Domain::kCharsExcludingSpaces: fMap = &maps.fNonWhitespaceMap; break;
        case Domain::kWords:                fMap = &maps.fWordsMap; break;
        case Domain::kLines:                fMap = &maps.fLinesMap; break;
    }
    if (fRandomizeOrder) {
        if (fMap) { fLocalMap = *fMap; }
        else {
            if (!fLocalMap) { fLocalMap.emplace(); } else { fLocalMap->clear(); }
            fLocalMap->reserve(fragment_count);
            for (size_t i = 0; i < fragment_count; ++i) { fLocalMap->push_back({i, 1, 0, 0}); }
        }
        skia_rs_skottie_layers_shuffle_domain_spans(
                reinterpret_cast<FfiDomainSpan*>(fLocalMap->data()), fLocalMap->size());
    }
}

void RangeSelector::modulateCoverage(TextAnimator::ModulatorBuffer& mbuf) const {
    if (mbuf.empty()) { return; }
    const TextAnimator::DomainMap* map = fLocalMap ? &fLocalMap.value() : fMap;
    const FfiRangeSelectorParams params{
        static_cast<uint8_t>(fUnits), static_cast<uint8_t>(fShape),
        fStart, fEnd, fOffset, fAmount, fEaseLo, fEaseHi, fSmoothness,
    };
    skia_rs_skottie_layers_modulate_range_coverage(
            &params, map ? reinterpret_cast<const FfiDomainSpan*>(map->data()) : nullptr,
            map ? map->size() : 0, map != nullptr,
            reinterpret_cast<FfiTextModulator*>(mbuf.data()), mbuf.size());
}

sk_sp<TextAnimator> TextAnimator::Make(const skjson::ObjectValue* janim,
                                       const AnimationBuilder* abuilder,
                                       AnimatablePropertyContainer* acontainer) {
    const skjson::ObjectValue* jprops = janim ? static_cast<const skjson::ObjectValue*>((*janim)["a"]) : nullptr;
    if (!jprops) { return nullptr; }
    std::vector<sk_sp<RangeSelector>> sels;
    if (const skjson::ArrayValue* jsels = (*janim)["s"]) {
        sels.reserve(jsels->size());
        for (const skjson::ObjectValue* js : *jsels) {
            if (auto s = RangeSelector::Make(js, abuilder, acontainer)) { sels.push_back(std::move(s)); }
        }
    } else if (auto s = RangeSelector::Make((*janim)["s"], abuilder, acontainer)) {
        sels.push_back(std::move(s));
    }
    return sk_sp<TextAnimator>(new TextAnimator(std::move(sels), *jprops, abuilder, acontainer));
}

void TextAnimator::updateDomainMaps(const DomainMaps& maps, size_t n) {
    for (auto& s : fSelectors) { s->updateDomainMap(maps, n); }
}

void TextAnimator::modulateProps(ModulatorBuffer& buf) const {
    const float init = fSelectors.empty() ? 1.f : 0.f;
    for (auto& m : buf) { m.coverage = init; }
    for (const auto& s : fSelectors) { s->modulateCoverage(buf); }
    const SkV3 pos = static_cast<SkV3>(fTextProps.position);
    const SkV3 scl = static_cast<SkV3>(fTextProps.scale);
    const FfiAnimatedTextProps anim{
        {pos.x, pos.y, pos.z}, {scl.x, scl.y, scl.z},
        {fTextProps.rotation.x, fTextProps.rotation.y, fTextProps.rotation.z},
        static_cast<SkColor>(fTextProps.fill_color), static_cast<SkColor>(fTextProps.stroke_color),
        {fTextProps.blur.x, fTextProps.blur.y}, {fTextProps.line_spacing.x, fTextProps.line_spacing.y},
        fTextProps.opacity, fTextProps.fill_opacity, fTextProps.stroke_opacity,
        fTextProps.tracking, fTextProps.stroke_width,
        static_cast<bool>(fHasFillColor), static_cast<bool>(fHasStrokeColor),
        static_cast<bool>(fHasFillOpacity), static_cast<bool>(fHasStrokeOpacity),
        static_cast<bool>(fHasOpacity),
    };
    skia_rs_skottie_layers_modulate_text_props(
            reinterpret_cast<FfiTextModulator*>(buf.data()), buf.size(), &anim);
}

TextAnimator::TextAnimator(std::vector<sk_sp<RangeSelector>>&& selectors,
                           const skjson::ObjectValue& jprops,
                           const AnimationBuilder* abuilder,
                           AnimatablePropertyContainer* acontainer)
    : fSelectors(std::move(selectors)), fRequiresAnchorPoint(false), fRequiresLineAdjustments(false) {
    acontainer->bind(*abuilder, jprops["p"], fTextProps.position);
    fRequiresLineAdjustments |= acontainer->bind(*abuilder, jprops["t" ], fTextProps.tracking);
    fRequiresLineAdjustments |= acontainer->bind(*abuilder, jprops["ls"], fTextProps.line_spacing);
    fRequiresAnchorPoint     |= acontainer->bind(*abuilder, jprops["s" ], fTextProps.scale);
    fRequiresAnchorPoint     |= acontainer->bind(*abuilder, jprops["rx"], fTextProps.rotation.x);
    fRequiresAnchorPoint     |= acontainer->bind(*abuilder, jprops["ry"], fTextProps.rotation.y);
    fRequiresAnchorPoint     |= acontainer->bind(*abuilder, jprops["r" ], fTextProps.rotation.z);
    fHasFillColor     = acontainer->bind(*abuilder, jprops["fc"], fTextProps.fill_color);
    fHasStrokeColor   = acontainer->bind(*abuilder, jprops["sc"], fTextProps.stroke_color);
    fHasFillOpacity   = acontainer->bind(*abuilder, jprops["fo"], fTextProps.fill_opacity);
    fHasStrokeOpacity = acontainer->bind(*abuilder, jprops["so"], fTextProps.stroke_opacity);
    fHasOpacity       = acontainer->bind(*abuilder, jprops["o" ], fTextProps.opacity);
    fHasBlur          = acontainer->bind(*abuilder, jprops["bl"], fTextProps.blur);
    acontainer->bind(*abuilder, jprops["sw"], fTextProps.stroke_width);
}

namespace {

class GlyphTextNode final : public sksg::GeometryNode {
public:
    explicit GlyphTextNode(Shaper::ShapedGlyphs&& g) : fGlyphs(std::move(g)) {}
    const Shaper::ShapedGlyphs* glyphs() const { return &fGlyphs; }
protected:
    SkRect onRevalidate(sksg::InvalidationController*, const SkMatrix&) override {
        return fGlyphs.computeBounds(Shaper::ShapedGlyphs::BoundsType::kTight);
    }
    void onDraw(SkCanvas* c, const SkPaint& p) const override { fGlyphs.draw(c, {0, 0}, p); }
    void onClip(SkCanvas* c, bool aa) const override { c->clipPath(this->asPath(), aa); }
    bool onContains(const SkPoint& p) const override { return this->asPath().contains(p.x(), p.y()); }
    SkPath onAsPath() const override { return SkPath(); }
private:
    const Shaper::ShapedGlyphs fGlyphs;
};

} // namespace

class TextAdapter::GlyphDecoratorNode final : public sksg::Group {
public:
    GlyphDecoratorNode(sk_sp<GlyphDecorator> d, float scale) : fDecorator(std::move(d)), fScale(scale) {}
    void updateFragmentData(const std::vector<TextAdapter::FragmentRec>& recs) {
        fFragCount = recs.size();
        fFragInfo = std::make_unique<FragInfo[]>(fFragCount);
        for (size_t i = 0; i < fFragCount; ++i) {
            fFragInfo[i] = {recs[i].fGlyphs, recs[i].fMatrixNode, recs[i].fAdvance};
        }
        fDecoratorInfo = std::make_unique<GlyphDecorator::GlyphInfo[]>(fFragCount);
    }
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto bounds = Group::onRevalidate(ic, ctm);
        for (size_t i = 0; i < fFragCount; ++i) {
            const auto* g = fFragInfo[i].fGlyphs;
            fDecoratorInfo[i] = {
                g->computeBounds(Shaper::ShapedGlyphs::BoundsType::kTight),
                sksg::TransformPriv::As<SkMatrix>(fFragInfo[i].fMatrixNode),
                g->fClusters.empty() ? 0 : g->fClusters.front(),
                fFragInfo[i].fAdvance,
            };
        }
        return bounds;
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        auto local = ScopedRenderContext(c, ctx).setIsolation(this->bounds(), c->getTotalMatrix(), true);
        Group::onRender(c, local);
        fDecorator->onDecorate(c, {SkSpan(fDecoratorInfo.get(), fFragCount), fScale});
    }
private:
    struct FragInfo { const Shaper::ShapedGlyphs* fGlyphs; sk_sp<sksg::Matrix<SkM44>> fMatrixNode; float fAdvance; };
    const sk_sp<GlyphDecorator> fDecorator;
    const float fScale;
    std::unique_ptr<FragInfo[]> fFragInfo;
    std::unique_ptr<GlyphDecorator::GlyphInfo[]> fDecoratorInfo;
    size_t fFragCount = 0;
};

struct TextAdapter::PathInfo {
    ShapeValue  fPath;
    ScalarValue fPathFMargin = 0, fPathLMargin = 0, fPathPerpendicular = 0, fPathReverse = 0;
    void updateContourData() {
        const bool rev = fPathReverse != 0;
        if (fPath != fCurrentPath || rev != fCurrentReversed) {
            auto path = static_cast<SkPath>(fPath);
            if (rev) { path = SkPathPriv::ReversePath(path); }
            SkContourMeasureIter iter(path, false);
            fCurrentMeasure = iter.next();
            fCurrentClosed = path.isLastContourClosed();
            fCurrentReversed = rev;
            fCurrentPath = fPath;
            SkASSERT(!iter.next());
        }
    }
    float pathLength() const { return fCurrentMeasure ? fCurrentMeasure->length() : 0; }
    SkM44 getMatrix(float dist, SkTextUtils::Align align) const {
        if (!fCurrentMeasure) { return SkM44(); }
        const float plen = fCurrentMeasure->length();
        const float qd = skia_rs_skottie_layers_path_query_distance(
                dist, static_cast<uint8_t>(align), fPathFMargin, fPathLMargin, fCurrentClosed, plen);
        SkPoint pos; SkVector tan;
        if (!fCurrentMeasure->getPosTan(qd, &pos, &tan)) { return SkM44(); }
        float m44[16];
        skia_rs_skottie_layers_path_pos_tan_matrix(qd, plen, pos.x(), pos.y(), tan.x(), tan.y(),
                                                   fPathPerpendicular != 0, m44);
        return m44_from_col_major(m44);
    }
private:
    ShapeValue fCurrentPath;
    sk_sp<SkContourMeasure> fCurrentMeasure;
    bool fCurrentReversed = false, fCurrentClosed = false;
};

sk_sp<TextAdapter> TextAdapter::Make(const skjson::ObjectValue& jlayer, const AnimationBuilder* abuilder,
                                     sk_sp<SkFontMgr> fm, sk_sp<CustomFont::GlyphCompMapper> cgm,
                                     sk_sp<Logger> logger, sk_sp<::SkShapers::Factory> factory) {
    const skjson::ObjectValue* jt = jlayer["t"];
    const skjson::ObjectValue* jd = jt ? static_cast<const skjson::ObjectValue*>((*jt)["d"]) : nullptr;
    if (!jd) { abuilder->log(Logger::Level::kError, &jlayer, "Invalid text layer."); return nullptr; }

    const skjson::ObjectValue* jm = (*jt)["m"];
    const auto apg = static_cast<AnchorPointGrouping>(
            skia_rs_skottie_layers_anchor_point_grouping(jm ? ParseDefault<int>((*jm)["g"], 1) : 1));
    auto adapter = sk_sp<TextAdapter>(new TextAdapter(
            std::move(fm), std::move(cgm), std::move(logger), std::move(factory), apg));
    adapter->bind(*abuilder, jd, adapter->fText.fCurrentValue);
    if (jm) { adapter->bind(*abuilder, (*jm)["a"], adapter->fGroupingAlignment); }

    if (const skjson::ArrayValue* janims = (*jt)["a"]) {
        adapter->fAnimators.reserve(janims->size());
        for (const skjson::ObjectValue* ja : *janims) {
            if (auto a = TextAnimator::Make(ja, abuilder, adapter.get())) {
                adapter->fHasBlurAnimator         |= a->hasBlur();
                adapter->fRequiresAnchorPoint     |= a->requiresAnchorPoint();
                adapter->fRequiresLineAdjustments |= a->requiresLineAdjustments();
                adapter->fAnimators.push_back(std::move(a));
            }
        }
    }

    if (const skjson::ObjectValue* jpath = (*jt)["p"]) {
        const auto midx = ParseDefault<size_t>((*jpath)["m"], std::numeric_limits<size_t>::max());
        const skjson::ArrayValue* jmasks = jlayer["masksProperties"];
        if (jmasks && midx < jmasks->size()) {
            if (const skjson::ObjectValue* mask = (*jmasks)[midx]) {
                auto pi = std::make_unique<PathInfo>();
                adapter->bind(*abuilder, (*mask)["pt"], &pi->fPath);
                adapter->bind(*abuilder, (*jpath)["f"], &pi->fPathFMargin);
                adapter->bind(*abuilder, (*jpath)["l"], &pi->fPathLMargin);
                adapter->bind(*abuilder, (*jpath)["p"], &pi->fPathPerpendicular);
                adapter->bind(*abuilder, (*jpath)["r"], &pi->fPathReverse);
                skottie::Parse((*jpath)["p"], &pi->fPathPerpendicular);
                skottie::Parse((*jpath)["r"], &pi->fPathReverse);
                adapter->fRequiresAnchorPoint = true;
                adapter->fPathInfo = std::move(pi);
            }
        }
    }

    abuilder->dispatchTextProperty(adapter, jd);
    return adapter;
}

TextAdapter::TextAdapter(sk_sp<SkFontMgr> fm, sk_sp<CustomFont::GlyphCompMapper> cgm,
                         sk_sp<Logger> l, sk_sp<SkShapers::Factory> f, AnchorPointGrouping apg)
    : fRoot(sksg::Group::Make()), fFontMgr(std::move(fm)), fCustomGlyphMapper(std::move(cgm))
    , fLogger(std::move(l)), fShapingFactory(std::move(f)), fAnchorPointGrouping(apg)
    , fHasBlurAnimator(false), fRequiresAnchorPoint(false), fRequiresLineAdjustments(false) {}

TextAdapter::~TextAdapter() = default;

std::vector<sk_sp<sksg::RenderNode>> TextAdapter::buildGlyphCompNodes(Shaper::ShapedGlyphs& glyphs) const {
    std::vector<sk_sp<sksg::RenderNode>> draws;
    if (!fCustomGlyphMapper) { return draws; }
    size_t run_offset = 0;
    for (auto& run : glyphs.fRuns) {
        for (size_t i = 0; i < run.fSize; ++i) {
            const size_t go = run_offset + i;
            if (auto gc = fCustomGlyphMapper->getGlyphComp(run.fFont.getTypeface(), glyphs.fGlyphIDs[go])) {
                const float sc = fText->fTextSize * fTextShapingScale;
                draws.push_back(sksg::TransformEffect::Make(
                        std::move(gc), SkMatrix::Translate(glyphs.fGlyphPos[go]) * SkMatrix::Scale(sc, sc)));
                glyphs.fGlyphIDs.erase(glyphs.fGlyphIDs.begin() + go);
                glyphs.fGlyphPos.erase(glyphs.fGlyphPos.begin() + go);
                if (!glyphs.fClusters.empty()) { glyphs.fClusters.erase(glyphs.fClusters.begin() + go); }
                --i; --run.fSize;
            }
        }
        run_offset += run.fSize;
    }
    return draws;
}

void TextAdapter::addFragment(Shaper::Fragment& frag, sksg::Group* container) {
    FragmentRec rec;
    rec.fOrigin = frag.fOrigin; rec.fAdvance = frag.fAdvance; rec.fAscent = frag.fAscent;
    rec.fMatrixNode = sksg::Matrix<SkM44>::Make(SkM44::Translate(frag.fOrigin.x(), frag.fOrigin.y()));
    auto draws = this->buildGlyphCompNodes(frag.fGlyphs);
    auto text_node = sk_make_sp<GlyphTextNode>(std::move(frag.fGlyphs));
    rec.fGlyphs = text_node->glyphs();
    SkASSERT(fText->fHasFill || fText->fHasStroke);

    auto add_fill = [&]() {
        if (!fText->fHasFill) { return; }
        rec.fFillColorNode = sksg::Color::Make(fText->fFillColor);
        rec.fFillColorNode->setAntiAlias(true);
        draws.push_back(sksg::Draw::Make(text_node, rec.fFillColorNode));
    };
    auto add_stroke = [&]() {
        if (!fText->fHasStroke) { return; }
        rec.fStrokeColorNode = sksg::Color::Make(fText->fStrokeColor);
        rec.fStrokeColorNode->setAntiAlias(true);
        rec.fStrokeColorNode->setStyle(SkPaint::kStroke_Style);
        rec.fStrokeColorNode->setStrokeWidth(fText->fStrokeWidth * fTextShapingScale);
        rec.fStrokeColorNode->setStrokeJoin(fText->fStrokeJoin);
        draws.push_back(sksg::Draw::Make(text_node, rec.fStrokeColorNode));
    };
    if (fText->fPaintOrder == TextPaintOrder::kFillStroke) { add_fill(); add_stroke(); }
    else { add_stroke(); add_fill(); }
    draws.shrink_to_fit();

    auto dn = draws.size() > 1 ? sksg::Group::Make(std::move(draws)) : std::move(draws[0]);
    if (fHasBlurAnimator) {
        rec.fBlur = sksg::BlurImageFilter::Make();
        dn = sksg::ImageFilterEffect::Make(std::move(dn), rec.fBlur);
    }
    container->addChild(sksg::TransformEffect::Make(std::move(dn), rec.fMatrixNode));
    fFragments.push_back(std::move(rec));
}

void TextAdapter::buildDomainMaps(const Shaper::Result& res) {
    fMaps.fNonWhitespaceMap.clear(); fMaps.fWordsMap.clear(); fMaps.fLinesMap.clear();
    std::vector<FfiFragmentMeta> metas;
    metas.reserve(res.fFragments.size());
    for (const auto& f : res.fFragments) { metas.push_back({f.fAdvance, f.fAscent, f.fLineIndex, f.fIsWhitespace}); }
    auto recv = [](void* ctx, const FfiDomainSpan* nws, size_t nl,
                   const FfiDomainSpan* wrd, size_t wl, const FfiDomainSpan* lin, size_t ll) {
        auto* m = static_cast<TextAnimator::DomainMaps*>(ctx);
        auto cp = [](TextAnimator::DomainMap& d, const FfiDomainSpan* s, size_t n) {
            const auto* p = reinterpret_cast<const TextAnimator::DomainSpan*>(s);
            d.assign(p, p + n);
        };
        cp(m->fNonWhitespaceMap, nws, nl); cp(m->fWordsMap, wrd, wl); cp(m->fLinesMap, lin, ll);
    };
    skia_rs_skottie_layers_build_domain_maps(metas.data(), metas.size(), recv, &fMaps);
    for (auto& a : fAnimators) { a->updateDomainMaps(fMaps, res.fFragments.size()); }
}

void TextAdapter::setText(const TextValue& txt) { fText.fCurrentValue = txt; this->onSync(); }

uint32_t TextAdapter::shaperFlags() const {
    return skia_rs_skottie_layers_shaper_flags(!fAnimators.empty(), fPathInfo != nullptr,
            fText->fMaxLines, fText->fDecorator != nullptr, fRequiresAnchorPoint);
}

void TextAdapter::reshape() {
    const Shaper::TextDesc td = {
        fText->fTypeface,
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fTextSize),
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fMinTextSize),
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fMaxTextSize),
        fText->fLineHeight, fText->fLineShift, fText->fAscent,
        fText->fHAlign, fText->fVAlign, fText->fResize, fText->fLineBreak,
        fText->fDirection, fText->fCapitalization, fText->fMaxLines, this->shaperFlags(),
        fText->fLocale.isEmpty() ? nullptr : fText->fLocale.c_str(),
        fText->fFontFamily.isEmpty() ? nullptr : fText->fFontFamily.c_str(),
        fText->fTextTracking,
    };
    auto res = Shaper::Shape(fText->fText, td, fText->fBox, fFontMgr, fShapingFactory);
    if (fLogger) {
        if (res.fFragments.empty() && fText->fText.size() > 0) {
            fLogger->log(Logger::Level::kError, SkStringPrintf("Text layout failed for '%s'.", fText->fText.c_str()).c_str());
            fLogger = nullptr;
        }
        if (fLogger && res.fMissingGlyphCount > 0) {
            fLogger->log(Logger::Level::kWarning, SkStringPrintf("Missing %zu glyphs for '%s'.",
                                                                 res.fMissingGlyphCount, fText->fText.c_str()).c_str());
            fLogger = nullptr;
        }
    }
    fTextShapingScale = res.fScale;
    fRoot->clear(); fFragments.clear();
    fFragments.reserve(res.fFragments.size());
    sksg::Group* container = fRoot.get();
    sk_sp<GlyphDecoratorNode> dec;
    if (fText->fDecorator) {
        dec = sk_make_sp<GlyphDecoratorNode>(fText->fDecorator, fTextShapingScale);
        container = dec.get();
    }
    for (auto& frag : res.fFragments) { this->addFragment(frag, container); }
    if (dec) { dec->updateFragmentData(fFragments); fRoot->addChild(std::move(dec)); }
    if (!fAnimators.empty() || fPathInfo) { this->buildDomainMaps(res); }
}

void TextAdapter::onSync() {
    if (!fText->fHasFill && !fText->fHasStroke) { return; }
    if (fText.hasChanged()) { this->reshape(); }
    if (fFragments.empty()) { return; }
    if (fPathInfo) { fPathInfo->updateContourData(); }

    TextAnimator::ResolvedProps seed;
    seed.fill_color = fText->fFillColor; seed.stroke_color = fText->fStrokeColor;
    seed.stroke_width = fText->fStrokeWidth;
    TextAnimator::ModulatorBuffer buf(fFragments.size(), {seed, 0});
    for (const auto& a : fAnimators) { a->modulateProps(buf); }

    const TextAnimator::DomainMap* gdom =
        fAnchorPointGrouping == AnchorPointGrouping::kWord ? &fMaps.fWordsMap :
        fAnchorPointGrouping == AnchorPointGrouping::kLine ? &fMaps.fLinesMap : nullptr;

    size_t gidx = 0;
    SkV2 cur_line_off = {0, 0};
    const float af = skia_rs_skottie_layers_text_adapter_align_factor(static_cast<uint8_t>(fText->fHAlign));
    const auto* fbuf = reinterpret_cast<const FfiTextModulator*>(buf.data());

    for (const auto& ls : fMaps.fLinesMap) {
        float sp[2] = {0, 0}, ltrack = 0;
        skia_rs_skottie_layers_linewide_props(
                fRequiresLineAdjustments, fbuf, buf.size(), ls.fOffset, ls.fCount, sp, &ltrack);
        const float align_off = -ltrack * af;
        if (&ls != &fMaps.fLinesMap.front() && ls.fCount) {
            cur_line_off += SkV2{sp[0], sp[1]} / ls.fCount;
        }
        float tacc = 0;
        for (size_t i = ls.fOffset; i < ls.fOffset + ls.fCount; ++i) {
            if (gdom && i >= (*gdom)[gidx].fOffset + (*gdom)[gidx].fCount) { ++gidx; }
            const auto& p = buf[i].props;
            const float tb = i > ls.fOffset ? p.tracking * 0.5f : 0.0f;
            const float ta = i < ls.fOffset + ls.fCount - 1 ? p.tracking * 0.5f : 0.0f;
            const SkV2 foff = cur_line_off + SkV2{align_off + tacc + tb, 0};
            tacc += tb + ta;
            this->pushPropsToFragment(p, fFragments[i], foff, fGroupingAlignment * .01f,
                                      gdom ? &(*gdom)[gidx] : nullptr);
        }
    }
}

SkV2 TextAdapter::fragmentAnchorPoint(const FragmentRec& rec, const SkV2& ga,
                                      const TextAnimator::DomainSpan* gspan) const {
    float sox = 0, soy = 0, sadv = 0, sasc = 0;
    if (fAnchorPointGrouping == AnchorPointGrouping::kWord ||
        fAnchorPointGrouping == AnchorPointGrouping::kLine) {
        SkASSERT(gspan);
        sox = fFragments[gspan->fOffset].fOrigin.fX; soy = fFragments[gspan->fOffset].fOrigin.fY;
        sadv = gspan->fAdvance; sasc = gspan->fAscent;
    }
    const float bx[4] = {fText->fBox.fLeft, fText->fBox.fTop, fText->fBox.fRight, fText->fBox.fBottom};
    float xy[2];
    skia_rs_skottie_layers_fragment_anchor_point(
            static_cast<uint8_t>(fAnchorPointGrouping),
            rec.fOrigin.fX, rec.fOrigin.fY, rec.fAdvance, rec.fAscent,
            sox, soy, sadv, sasc, bx, ga.x, ga.y, xy);
    return {xy[0], xy[1]};
}

SkM44 TextAdapter::fragmentMatrix(const TextAnimator::ResolvedProps& props,
                                  const FragmentRec& rec, const SkV2& foff) const {
    const SkV3 pos = {props.position.x + rec.fOrigin.fX + foff.x,
                      props.position.y + rec.fOrigin.fY + foff.y, props.position.z};
    if (!fPathInfo) { return SkM44::Translate(pos.x, pos.y, pos.z); }
    const float bx[4] = {fText->fBox.fLeft, fText->fBox.fTop, fText->fBox.fRight, fText->fBox.fBottom};
    float pdist = 0, pt[3] = {0, 0, 0};
    skia_rs_skottie_layers_path_text_params(pos.x, pos.y, pos.z, bx,
            static_cast<uint8_t>(fText->fHAlign), fPathInfo->pathLength(), &pdist, pt);
    return fPathInfo->getMatrix(pdist, fText->fHAlign) * SkM44::Translate(pt[0], pt[1], pt[2]);
}

void TextAdapter::pushPropsToFragment(const TextAnimator::ResolvedProps& props, const FragmentRec& rec,
                                      const SkV2& foff, const SkV2& ga,
                                      const TextAnimator::DomainSpan* gspan) const {
    const auto ap = this->fragmentAnchorPoint(rec, ga, gspan);
    float bcm[16], ocm[16];
    this->fragmentMatrix(props, rec, ap + foff).getColMajor(bcm);
    skia_rs_skottie_layers_compose_fragment_m44(bcm, props.rotation.x, props.rotation.y, props.rotation.z,
            props.scale.x, props.scale.y, props.scale.z, ap.x, ap.y, ocm);
    rec.fMatrixNode->setMatrix(m44_from_col_major(ocm));
    if (rec.fFillColorNode) {
        const uint32_t a = static_cast<uint32_t>(
                SkScalarRoundToInt(props.opacity * static_cast<float>(SkColorGetA(props.fill_color))));
        rec.fFillColorNode->setColor(SkColorSetA(props.fill_color, a));
    }
    if (rec.fStrokeColorNode) {
        const uint32_t a = static_cast<uint32_t>(
                SkScalarRoundToInt(props.opacity * static_cast<float>(SkColorGetA(props.stroke_color))));
        rec.fStrokeColorNode->setColor(SkColorSetA(props.stroke_color, a));
        rec.fStrokeColorNode->setStrokeWidth(props.stroke_width * fTextShapingScale);
    }
    if (rec.fBlur) {
        rec.fBlur->setSigma({props.blur.x * kBlurSizeToSigma, props.blur.y * kBlurSizeToSigma});
    }
}

bool Parse(const skjson::Value& jv, const AnimationBuilder& abuilder, TextValue* v) {
    const skjson::ObjectValue* jtxt = jv;
    if (!jtxt) { return false; }
    const skjson::StringValue *fname = (*jtxt)["f"], *text = (*jtxt)["t"];
    const skjson::NumberValue *tsize = (*jtxt)["s"], *lh = (*jtxt)["lh"];
    if (!fname || !text || !tsize || !lh) { return false; }

    const auto* font = abuilder.findFont(SkString(fname->begin(), fname->size()));
    if (!font) { abuilder.log(Logger::Level::kError, nullptr, "Unknown font: \"%s\".", fname->begin()); return false; }

    v->fText.set(text->begin(), text->size());
    v->fTextSize = **tsize; v->fLineHeight = **lh;
    v->fTypeface = font->fTypeface; v->fFontFamily = font->fFamily;
    v->fAscent = skia_rs_skottie_layers_text_ascent(font->fAscentPct, v->fTextSize);
    v->fLineShift = ParseDefault((*jtxt)["ls"], 0.0f);
#if !defined(SK_DISABLE_SKOTTIE_TRACKING)
    v->fTextTracking = ParseDefault((*jtxt)["tr"], 0.0f);
#endif
    v->fHAlign = static_cast<SkTextUtils::Align>(skia_rs_skottie_layers_text_h_align(ParseDefault<size_t>((*jtxt)["j"], 0)));
    if (const skjson::ArrayValue* jsz = (*jtxt)["sz"]; jsz && jsz->size() == 2) {
        v->fBox.setWH(ParseDefault<SkScalar>((*jsz)[0], 0), ParseDefault<SkScalar>((*jsz)[1], 0));
    }
    if (const skjson::ArrayValue* jps = (*jtxt)["ps"]; jps && jps->size() == 2) {
        v->fBox.offset(ParseDefault<SkScalar>((*jps)[0], 0), ParseDefault<SkScalar>((*jps)[1], 0));
    }
    v->fDirection = static_cast<Shaper::Direction>(skia_rs_skottie_layers_text_direction(ParseDefault<size_t>((*jtxt)["d"], 0)));
    v->fResize = static_cast<Shaper::ResizePolicy>(skia_rs_skottie_layers_text_resize(
            ParseDefault<size_t>((*jtxt)["rs"], 0), ParseDefault<size_t>((*jtxt)["sk_rs"], 0)));
    v->fMinTextSize = ParseDefault<SkScalar>((*jtxt)["mf"], 0.0f);
    v->fMaxTextSize = ParseDefault<SkScalar>((*jtxt)["xf"], std::numeric_limits<float>::max());
    v->fMaxLines = ParseDefault<size_t>((*jtxt)["xl"], 0);
    v->fLineBreak = static_cast<Shaper::LinebreakPolicy>(
            skia_rs_skottie_layers_text_linebreak(v->fBox.isEmpty(), ParseDefault((*jtxt)["m"], -1)));
    v->fCapitalization = static_cast<Shaper::Capitalization>(
            skia_rs_skottie_layers_text_capitalization(ParseDefault<size_t>((*jtxt)["ca"], 0)));

    size_t vj = 0, sk_vj = 0;
    const bool has_vj = skottie::Parse((*jtxt)["vj"], &vj);
    const bool has_sk_vj = !has_vj && skottie::Parse((*jtxt)["sk_vj"], &sk_vj);
    const auto va = skia_rs_skottie_layers_text_valign(
            v->fBox.isEmpty(), has_vj, vj, has_sk_vj, sk_vj, static_cast<uint8_t>(v->fResize));
    v->fVAlign = static_cast<Shaper::VAlign>(va.valign);
    v->fResize = static_cast<Shaper::ResizePolicy>(va.resize);
    if (va.warn_kind == 1) { abuilder.log(Logger::Level::kWarning, nullptr, "Ignoring unknown 'vj' value: %zu", vj); }
    else if (va.warn_kind == 2) { abuilder.log(Logger::Level::kWarning, nullptr, "Ignoring unknown 'sk_vj' value: %zu", sk_vj); }

    auto parse_color = [](const skjson::ArrayValue* jc, SkColor* c) {
        ColorValue cv;
        if (!jc || !skottie::Parse(*jc, static_cast<VectorValue*>(&cv))) { return false; }
        *c = cv;
        return true;
    };
    v->fHasFill = parse_color((*jtxt)["fc"], &v->fFillColor);
    v->fHasStroke = parse_color((*jtxt)["sc"], &v->fStrokeColor);
    if (v->fHasStroke) {
        v->fStrokeWidth = ParseDefault((*jtxt)["sw"], 1.0f);
        v->fPaintOrder = ParseDefault((*jtxt)["of"], true) ? TextPaintOrder::kFillStroke : TextPaintOrder::kStrokeFill;
        v->fStrokeJoin = kPaintJoins[skia_rs_skottie_layers_stroke_join(ParseDefault<size_t>((*jtxt)["lj"], 1))];
    }
    return true;
}

} // namespace skottie::internal

// ============================================================================
// 24–25. TextShaper & StrictLinebreakUnicode
// ============================================================================

namespace skottie {
namespace {

using namespace skia_private;

class ResultBuilder final : public SkShaper::RunHandler {
public:
    ResultBuilder(const Shaper::TextDesc& desc, const SkRect& box, const sk_sp<SkFontMgr>& fm,
                  const sk_sp<SkShapers::Factory>& sf)
        : fDesc(desc), fBox(box)
        , fHAlignFactor(skia_rs_skottie_layers_shaper_h_align_factor(static_cast<uint8_t>(fDesc.fHAlign)))
        , fFont(fDesc.fTypeface, fDesc.fTextSize), fFontMgr(fm), fShapingFactory(sf) {
        SkASSERT(fShapingFactory);
        fShaper = fShapingFactory->makeShaper(fFontMgr);
        if (!fShaper) {
            fShaper = SkShapers::Primitive::PrimitiveText();
            fShapingFactory = SkShapers::Primitive::Factory();
        }
        fFont.setHinting(SkFontHinting::kNone);
        fFont.setSubpixel(true);
        fFont.setLinearMetrics(true);
        fFont.setBaselineSnap(false);
        fFont.setEdging(SkFont::Edging::kAntiAlias);
    }

    void beginLine() override {
        fLineGlyphs.reset(0); fLinePos.reset(0); fLineClusters.reset(0); fLineRuns.clear();
        fLineGlyphCount = 0; fCurrentPosition = fOffset; fPendingLineAdvance = {0, 0}; fLastLineDescent = 0;
    }
    void runInfo(const RunInfo& info) override {
        fPendingLineAdvance += info.fAdvance;
        SkFontMetrics m; info.fFont.getMetrics(&m);
        if (!fLineCount) { fFirstLineAscent = std::min(fFirstLineAscent, m.fAscent); }
        fLastLineDescent = std::max(fLastLineDescent, m.fDescent);
    }
    void commitRunInfo() override {}
    Buffer runBuffer(const RunInfo& info) override {
        if (!info.glyphCount) { return {}; }
        const size_t start = fLineGlyphCount;
        fLineGlyphCount += info.glyphCount;
        fLineGlyphs.realloc(fLineGlyphCount); fLinePos.realloc(fLineGlyphCount); fLineClusters.realloc(fLineGlyphCount);
        fLineRuns.push_back({info.fFont, info.glyphCount});
        const float ax = skia_rs_skottie_layers_run_alignment_offset(
                fPendingLineAdvance.x(), this->trackingAdvance(), fHAlignFactor, fBox.width());
        return {fLineGlyphs.get() + start, fLinePos.get() + start, nullptr,
                fLineClusters.get() + start, fCurrentPosition + SkVector{ax, 0}};
    }
    void commitRunBuffer(const RunInfo& info) override { fCurrentPosition += info.fAdvance; }

    void commitLine() override {
        fOffset.fY += fDesc.fLineHeight;
        if (!fLineRuns.empty() && fDesc.fHAlign != SkTextUtils::Align::kLeft_Align) {
            const size_t ws = skia_rs_skottie_layers_count_trailing_ws(
                    u8_ptr(fUTF8), fUTF8Len, fLineClusters.get(), fLineGlyphCount, fLineRuns.back().fSize);
            if (ws > 0) {
                fAdvanceBuffer.resize(ws);
                fLineRuns.back().fFont.getWidths({fLineGlyphs.data() + fLineGlyphCount - ws, ws},
                                                 {fAdvanceBuffer.data(), ws});
                const float off = skia_rs_skottie_layers_trailing_ws_offset(
                        fAdvanceBuffer.data(), ws, this->trackingAdvance(), fHAlignFactor);
                for (size_t i = 0; i < fLineGlyphCount; ++i) { fLinePos[i].fX += off; }
            }
        }
        const bool frag = (fDesc.fFlags & Shaper::Flags::kFragmentGlyphs) != 0;
        size_t roff = 0;
        for (const auto& rec : fLineRuns) {
            const auto* gs = fLineGlyphs.get() + roff;
            const auto* ps = fLinePos.get() + roff;
            const auto* cs = fLineClusters.get() + roff;
            if (frag) { this->commitFragmentedRun(rec, gs, ps, cs, fLineCount); }
            else { this->commitConsolidatedRun(rec, gs, ps, cs); }
            roff += rec.fSize;
        }
        fLineCount++;
    }

    Shaper::Result finalize(SkSize* shaped_size) {
        const bool need_vis = (fDesc.fVAlign != Shaper::VAlign::kTop &&
                               fDesc.fVAlign != Shaper::VAlign::kTopBaseline) || shaped_size != nullptr;
        const SkRect vb = need_vis ? fResult.computeVisualBounds() : SkRect::MakeEmpty();
        const float bx[4] = {fBox.fLeft, fBox.fTop, fBox.fRight, fBox.fBottom};
        const float vr[4] = {vb.fLeft, vb.fTop, vb.fRight, vb.fBottom};
        const auto fin = skia_rs_skottie_layers_finalize_vertical(
                static_cast<uint8_t>(fDesc.fVAlign), fDesc.fLineShift, fDesc.fLineHeight,
                this->ascent(), fLastLineDescent, fLineCount, bx, vr, shaped_size != nullptr);
        if (shaped_size) { *shaped_size = SkSize::Make(fin.shaped_w, fin.shaped_h); }
        if (fin.v_offset) {
            for (auto& f : fResult.fFragments) { f.fOrigin.fY += fin.v_offset; }
        }
        return std::move(fResult);
    }

    void shapeLine(const char* start, const char* end, size_t utf8_offset) {
        if (!fShaper) { return; }
        SkASSERT(start <= end);
        if (start == end) {
            this->beginLine(); this->commitLine();
            if (fDesc.fFlags & Shaper::Flags::kFragmentGlyphs) {
                fResult.fFragments.push_back({Shaper::ShapedGlyphs(), {fBox.x(), fBox.y()}, 0, 0, fLineCount - 1, false});
            }
            return;
        }
        if (skia_rs_skottie_layers_should_clip_top_line(
                static_cast<uint8_t>(fDesc.fVAlign), fOffset.y(), fBox.height(), this->ascent())) { return; }

        const float sw = fDesc.fLinebreak == Shaper::LinebreakPolicy::kExplicit ? SK_ScalarMax : fBox.width();
        const uint8_t bidi_lvl = fDesc.fDirection == Shaper::Direction::kLTR ? 0 : 1;
        const float track = skia_rs_skottie_layers_shaper_tracking_em(fDesc.fTextTracking);
        const size_t nbytes = SkToSizeT(end - start);

        auto lang = fDesc.fLocale
            ? std::make_unique<SkShaper::TrivialLanguageRunIterator>(fDesc.fLocale, nbytes)
            : SkShaper::MakeStdLanguageRunIterator(start, nbytes);
#if defined(SKOTTIE_TRIVIAL_FONTRUN_ITER)
        auto font = std::make_unique<SkShaper::TrivialFontRunIterator>(fFont, nbytes);
#else
        auto font = SkShaper::MakeFontMgrRunIterator(start, nbytes, fFont,
                fFontMgr ? fFontMgr : SkFontMgr::RefEmpty(), fDesc.fFontFamily,
                fFont.getTypeface()->fontStyle(), lang.get());
#endif
        auto bidi = fShapingFactory->makeBidiRunIterator(start, nbytes, bidi_lvl);
        if (!bidi) { bidi = std::make_unique<SkShaper::TrivialBiDiRunIterator>(bidi_lvl, nbytes); }
        constexpr SkFourByteTag kUnk = SkSetFourByteTag('Z', 'z', 'z', 'z');
        auto scpt = fShapingFactory->makeScriptRunIterator(start, nbytes, kUnk);
        if (!scpt) { scpt = std::make_unique<SkShaper::TrivialScriptRunIterator>(kUnk, nbytes); }
        if (!font || !bidi || !scpt || !lang) { return; }

        fUTF8 = start; fUTF8Len = nbytes; fUTF8Offset = utf8_offset;
        fShaper->shape({start, nbytes}, *font, *bidi, *scpt, *lang, {}, {.width = sw, .tracking = track}, this);
        fUTF8 = nullptr; fUTF8Len = 0;
    }

private:
    void commitFragmentedRun(const Shaper::RunRec& run, const SkGlyphID* gs, const SkPoint* ps,
                             const uint32_t* cs, uint32_t line_idx) {
        float asc = 0;
        const bool track_adv = (fDesc.fFlags & Shaper::Flags::kTrackFragmentAdvanceAscent) != 0;
        if (track_adv) {
            SkFontMetrics m; run.fFont.getMetrics(&m); asc = m.fAscent;
            fAdvanceBuffer.resize(run.fSize);
            run.fFont.getWidths({gs, run.fSize}, {fAdvanceBuffer.data(), run.fSize});
        }
        for (size_t i = 0; i < run.fSize; ++i) {
            fResult.fFragments.push_back({
                {{{run.fFont, 1}}, {gs[i]}, {{0, 0}},
                 (fDesc.fFlags & Shaper::kClusters) ? std::vector<size_t>{fUTF8Offset + cs[i]} : std::vector<size_t>{}},
                {fBox.x() + ps[i].fX, fBox.y() + ps[i].fY},
                track_adv ? fAdvanceBuffer[SkToInt(i)] : 0.0f, asc, line_idx,
                skia_rs_skottie_layers_is_shaper_whitespace(static_cast<uint8_t>(fUTF8[cs[i]])),
            });
            fResult.fMissingGlyphCount += (gs[i] == 0);
        }
    }
    void commitConsolidatedRun(const Shaper::RunRec& run, const SkGlyphID* gs,
                               const SkPoint* ps, const uint32_t* cs) {
        if (fResult.fFragments.empty()) {
            fResult.fFragments.push_back({{{}, {}, {}, {}}, {fBox.x(), fBox.y()}, 0, 0, 0, false});
        }
        auto& cg = fResult.fFragments.back().fGlyphs;
        cg.fRuns.push_back(run);
        cg.fGlyphIDs.insert(cg.fGlyphIDs.end(), gs, gs + run.fSize);
        cg.fGlyphPos.insert(cg.fGlyphPos.end(), ps, ps + run.fSize);
        for (size_t i = 0; i < run.fSize; ++i) { fResult.fMissingGlyphCount += (gs[i] == 0); }
        if (fDesc.fFlags & Shaper::kClusters) {
            cg.fClusters.reserve(cg.fClusters.size() + run.fSize);
            for (size_t i = 0; i < run.fSize; ++i) { cg.fClusters.push_back(fUTF8Offset + cs[i]); }
        }
    }
    SkScalar ascent() const { return fDesc.fAscent ? fDesc.fAscent : fFirstLineAscent; }
    SkScalar trackingAdvance() const {
        return skia_rs_skottie_layers_shaper_tracking_advance(fDesc.fTextTracking, fFont.getSize(), fFont.getScaleX());
    }

    const Shaper::TextDesc& fDesc;
    const SkRect& fBox;
    const float fHAlignFactor;
    SkFont fFont;
    const sk_sp<SkFontMgr> fFontMgr;
    std::unique_ptr<SkShaper> fShaper;
    sk_sp<SkShapers::Factory> fShapingFactory;
    AutoSTMalloc<64, SkGlyphID> fLineGlyphs;
    AutoSTMalloc<64, SkPoint> fLinePos;
    AutoSTMalloc<64, uint32_t> fLineClusters;
    STArray<16, Shaper::RunRec> fLineRuns;
    size_t fLineGlyphCount = 0;
    STArray<64, float, true> fAdvanceBuffer;
    SkPoint fCurrentPosition{0, 0}, fOffset{0, 0};
    SkVector fPendingLineAdvance{0, 0};
    uint32_t fLineCount = 0;
    float fFirstLineAscent = 0, fLastLineDescent = 0;
    const char* fUTF8 = nullptr;
    size_t fUTF8Len = 0, fUTF8Offset = 0;
    Shaper::Result fResult;
};

Shaper::Result ShapeImpl(const SkString& txt, const Shaper::TextDesc& desc, const SkRect& box,
                         const sk_sp<SkFontMgr>& fm, const sk_sp<SkShapers::Factory>& sf, SkSize* sz) {
    ResultBuilder rb(desc, box, fm, sf);
    struct Ctx { ResultBuilder* rb; const char* beg; } ctx{&rb, txt.c_str()};
    auto on_line = [](void* c, size_t s, size_t e) {
        auto* p = static_cast<Ctx*>(c);
        p->rb->shapeLine(p->beg + s, p->beg + e, s);
    };
    skia_rs_skottie_layers_split_explicit_lines(u8_ptr(txt.c_str()), txt.size(), on_line, &ctx);
    return rb.finalize(sz);
}

bool result_fits(const Shaper::Result& res, const SkSize& sz, const SkRect& box, const Shaper::TextDesc& d) {
    return skia_rs_skottie_layers_shaper_result_fits(
            d.fMaxLines, !res.fFragments.empty(),
            res.fFragments.empty() ? 0 : res.fFragments.back().fLineIndex,
            sz.width(), sz.height(), box.width(), box.height());
}

Shaper::Result ShapeToFit(const SkString& txt, const Shaper::TextDesc& orig, const SkRect& box,
                          const sk_sp<SkFontMgr>& fm, const sk_sp<SkShapers::Factory>& sf) {
    Shaper::Result best;
    if (box.isEmpty() || orig.fTextSize <= 0) { return best; }
    auto desc = orig;
    auto st = skia_rs_skottie_layers_shape_to_fit_init(desc.fTextSize, desc.fMinTextSize, desc.fMaxTextSize);
    for (size_t i = 0; i < 16; ++i) {
        desc.fTextSize = st.try_scale * orig.fTextSize;
        desc.fLineHeight = st.try_scale * orig.fLineHeight;
        desc.fLineShift = st.try_scale * orig.fLineShift;
        desc.fAscent = st.try_scale * orig.fAscent;
        SkSize sz = {0, 0};
        auto res = ShapeImpl(txt, desc, box, fm, sf, &sz);
        const bool fits = result_fits(res, sz, box, desc);
        if (fits) { best = std::move(res); best.fScale = st.try_scale; }
        if (!skia_rs_skottie_layers_shape_to_fit_step(&st, fits)) { break; }
    }
    return best;
}

SkString adjust_text(const SkString& txt, const Shaper::TextDesc& desc, SkUnicode* uc) {
    return (desc.fCapitalization == Shaper::Capitalization::kUpperCase && uc) ? uc->toUpper(txt) : txt;
}

class IntersectingBreakIterator final : public SkBreakIterator {
public:
    IntersectingBreakIterator(std::unique_ptr<SkBreakIterator> a, std::unique_ptr<SkBreakIterator> b)
        : fA(std::move(a)), fB(std::move(b)), fState(skia_rs_skottie_layers_intersect_break_init()) {
        SkASSERT(fA && fB);
    }
    Position first() override {
        const Position pa = fA->first();
        SkAssertResult(fB->first() == pa);
        return skia_rs_skottie_layers_intersect_break_set_first(&fState, pa);
    }
    Position current() override { return fState.current; }
    bool isDone() override { SkASSERT((fA->isDone() || fB->isDone()) == fState.done); return fState.done; }
    Position next() override {
        SkASSERT(fState.done || fA->current() == fB->current());
        Position pa = fState.current, pb = fState.current;
        bool done = fState.done;
        while (!done) {
            const uint8_t act = skia_rs_skottie_layers_intersect_break_next_action(&fState, pa, pb);
            if (act == 1) { pa = fA->next(); done = fA->isDone(); }
            else if (act == 2) { pb = fB->next(); done = fB->isDone(); }
            else { break; }
            if (pa == pb) { break; }
        }
        return skia_rs_skottie_layers_intersect_break_finish_next(&fState, pa, pb, done);
    }
    bool setText(const char t[], int n) override {
        skia_rs_skottie_layers_intersect_break_reset(&fState);
        return fA->setText(t, n) && fB->setText(t, n);
    }
    bool setText(const char16_t t[], int n) override {
        skia_rs_skottie_layers_intersect_break_reset(&fState);
        return fA->setText(t, n) && fB->setText(t, n);
    }
    Status status() override { SkUNREACHABLE; }
private:
    const std::unique_ptr<SkBreakIterator> fA, fB;
    IntersectingBreakState fState;
};

class StrictLinebreakUnicode final : public SkUnicode {
public:
    explicit StrictLinebreakUnicode(sk_sp<SkUnicode> uc) : fUnicode(std::move(uc)) { SkASSERT(fUnicode); }
    std::unique_ptr<SkBreakIterator> makeBreakIterator(const char loc[], BreakType bt) override {
        auto brk = fUnicode->makeBreakIterator(loc, bt);
        if (!brk || bt != BreakType::kLines) { return brk; }
        auto wbrk = fUnicode->makeBreakIterator(loc, BreakType::kWords);
        return wbrk ? std::make_unique<IntersectingBreakIterator>(std::move(brk), std::move(wbrk)) : std::move(brk);
    }
    SkString toUpper(const SkString& s) override { return fUnicode->toUpper(s); }
    SkString toUpper(const SkString& s, const char* l) override { return fUnicode->toUpper(s, l); }
    bool isControl(SkUnichar u) override { return fUnicode->isControl(u); }
    bool isWhitespace(SkUnichar u) override { return fUnicode->isWhitespace(u); }
    bool isSpace(SkUnichar u) override { return fUnicode->isSpace(u); }
    bool isTabulation(SkUnichar u) override { return fUnicode->isTabulation(u); }
    bool isHardBreak(SkUnichar u) override { return fUnicode->isHardBreak(u); }
    bool isDefaultIgnorable(SkUnichar u) override { return fUnicode->isDefaultIgnorable(u); }
    bool isEmoji(SkUnichar u) override { return fUnicode->isEmoji(u); }
    bool isEmojiComponent(SkUnichar u) override { return fUnicode->isEmojiComponent(u); }
    bool isEmojiModifierBase(SkUnichar u) override { return fUnicode->isEmojiModifierBase(u); }
    bool isEmojiModifier(SkUnichar u) override { return fUnicode->isEmojiModifier(u); }
    bool isRegionalIndicator(SkUnichar u) override { return fUnicode->isRegionalIndicator(u); }
    bool isIdeographic(SkUnichar u) override { return fUnicode->isIdeographic(u); }
    std::unique_ptr<SkBidiIterator> makeBidiIterator(const uint16_t t[], int c, SkBidiIterator::Direction d) override {
        return fUnicode->makeBidiIterator(t, c, d);
    }
    std::unique_ptr<SkBidiIterator> makeBidiIterator(const char t[], int c, SkBidiIterator::Direction d) override {
        return fUnicode->makeBidiIterator(t, c, d);
    }
    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType bt) override { return fUnicode->makeBreakIterator(bt); }
    bool getBidiRegions(const char u[], int n, TextDirection d, std::vector<BidiRegion>* r) override {
        return fUnicode->getBidiRegions(u, n, d, r);
    }
    bool getWords(const char u[], int n, const char* l, std::vector<Position>* r) override {
        return fUnicode->getWords(u, n, l, r);
    }
    bool getUtf8Words(const char u[], int n, const char* l, std::vector<Position>* r) override {
        return fUnicode->getUtf8Words(u, n, l, r);
    }
    bool getSentences(const char u[], int n, const char* l, std::vector<Position>* r) override {
        return fUnicode->getSentences(u, n, l, r);
    }
    bool computeCodeUnitFlags(char u[], int n, bool rt, skia_private::TArray<CodeUnitFlags, true>* r) override {
        return fUnicode->computeCodeUnitFlags(u, n, rt, r);
    }
    bool computeCodeUnitFlags(char16_t u[], int n, bool rt, skia_private::TArray<CodeUnitFlags, true>* r) override {
        return fUnicode->computeCodeUnitFlags(u, n, rt, r);
    }
    void reorderVisual(const BidiLevel rl[], int c, int32_t lfv[]) override { fUnicode->reorderVisual(rl, c, lfv); }
private:
    const sk_sp<SkUnicode> fUnicode;
};

} // namespace

Shaper::Result Shaper::Shape(const SkString& text, const TextDesc& desc, const SkPoint& pt,
                             const sk_sp<SkFontMgr>& fm, const sk_sp<SkShapers::Factory>& sf) {
    const auto adj = adjust_text(text, desc, sf->getUnicode());
    return (desc.fResize == ResizePolicy::kScaleToFit || desc.fResize == ResizePolicy::kDownscaleToFit)
        ? Result()
        : ShapeImpl(adj, desc, SkRect::MakeEmpty().makeOffset(pt.x(), pt.y()), fm, sf, nullptr);
}

Shaper::Result Shaper::Shape(const SkString& text, const TextDesc& desc, const SkRect& box,
                             const sk_sp<SkFontMgr>& fm, const sk_sp<SkShapers::Factory>& sf) {
    const auto adj = adjust_text(text, desc, sf->getUnicode());
    switch (desc.fResize) {
    case ResizePolicy::kNone:       return ShapeImpl(adj, desc, box, fm, sf, nullptr);
    case ResizePolicy::kScaleToFit: return ShapeToFit(adj, desc, box, fm, sf);
    case ResizePolicy::kDownscaleToFit: {
        SkSize sz;
        auto res = ShapeImpl(adj, desc, box, fm, sf, &sz);
        return result_fits(res, sz, box, desc) ? res : ShapeToFit(adj, desc, box, fm, sf);
    }
    }
    SkUNREACHABLE;
}

SkRect Shaper::ShapedGlyphs::computeBounds(BoundsType btype) const {
    auto bounds = SkRect::MakeEmpty();
    AutoSTArray<16, SkRect> gbounds;
    size_t off = 0;
    for (const auto& run : fRuns) {
        SkRect fb;
        if (btype == BoundsType::kConservative) {
            fb = SkFontPriv::GetFontBounds(run.fFont);
            if (fb.isEmpty()) { btype = BoundsType::kTight; }
        }
        if (btype == BoundsType::kConservative) {
            SkRect rb = SkRect::BoundsOrEmpty({fGlyphPos.data() + off, run.fSize});
            rb.fLeft += fb.left(); rb.fTop += fb.top(); rb.fRight += fb.right(); rb.fBottom += fb.bottom();
            bounds.join(rb);
        } else {
            gbounds.reset(SkToInt(run.fSize));
            run.fFont.getBounds({fGlyphIDs.data() + off, run.fSize}, gbounds, nullptr);
            for (size_t i = 0; i < run.fSize; ++i) { bounds.join(gbounds[SkToInt(i)].makeOffset(fGlyphPos[off + i])); }
        }
        off += run.fSize;
    }
    return bounds;
}

void Shaper::ShapedGlyphs::draw(SkCanvas* c, const SkPoint& origin, const SkPaint& paint) const {
    size_t off = 0;
    for (const auto& run : fRuns) {
        c->drawGlyphs({fGlyphIDs.data() + off, run.fSize}, {fGlyphPos.data() + off, run.fSize},
                      origin, run.fFont, paint);
        off += run.fSize;
    }
}

SkRect Shaper::Result::computeVisualBounds() const {
    auto bounds = SkRect::MakeEmpty();
    for (const auto& f : fFragments) {
        bounds.join(f.fGlyphs.computeBounds(ShapedGlyphs::BoundsType::kTight).makeOffset(f.fOrigin));
    }
    return bounds;
}

sk_sp<SkUnicode> SK_API MakeStrictLinebreakUnicode(sk_sp<SkUnicode> uc) {
    return uc ? sk_make_sp<StrictLinebreakUnicode>(std::move(uc)) : nullptr;
}

std::unique_ptr<SkBreakIterator> MakeIntersectingBreakIteratorForTesting(
        std::unique_ptr<SkBreakIterator> a, std::unique_ptr<SkBreakIterator> b) {
    return std::make_unique<IntersectingBreakIterator>(std::move(a), std::move(b));
}

} // namespace skottie
