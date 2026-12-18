/*
 * Thin C++ bridge delegating Fontations typeface/scaler/scanner/COLR logic to
 * safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/ports/SkTypeface_fontations.cpp
 * - src/ports/SkFontScanner_fontations.cpp
 * - src/ports/SkFontMgr_fontations_empty.cpp
 */

#include "include/ports/SkFontMgr_Fontations.h"
#include "include/ports/SkFontScanner_Fontations.h"
#include "include/ports/SkTypeface_fontations.h"

#include "include/codec/SkCodec.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkData.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkImage.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkStream.h"
#include "include/effects/SkGradient.h"
#include "include/private/SkMutex.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkScopeExit.h"
#include "src/partition_alloc/raw_ref.h"
#include "src/ports/SkFontScanner_fontations_priv.h"
#include "src/ports/SkTypeface_fontations_priv.h"
#include "src/ports/fontations/src/skpath_bridge.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"
#include "src/sfnt/SkOTUtils.h"

#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace {

template <typename T>
rust::Slice<T> toSlice(SkSpan<T> span) {
    return rust::Slice<T>(span.data(), span.size());
}

static void check_png() {
    SkASSERTF(SkCodecs::HasDecoder("png"),
              "No PNG decoder registered. A call to SkCodecs::Register is necessary.");
}

[[maybe_unused]] static inline const constexpr bool kSkShowTextBlitCoverage = false;

sk_sp<const SkData> streamToData(const std::unique_ptr<SkStreamAsset>& font_data) {
    if (!font_data) {
        return SkData::MakeEmpty();
    }
    if (font_data->getData()) {
        return font_data->getData();
    }
    if (font_data->getMemoryBase() && font_data->getLength()) {
        return SkData::MakeWithCopy(font_data->getMemoryBase(), font_data->getLength());
    }
    font_data->rewind();
    return SkData::MakeFromStream(font_data.get(), font_data->getLength());
}

sk_sp<const SkData> make_data_avoiding_copy(SkStreamAsset* stream) {
    if (!stream) {
        return SkData::MakeEmpty();
    }
    if (stream->getData()) {
        return stream->getData();
    }
    if (stream->getMemoryBase() && stream->getLength()) {
        return SkData::MakeWithoutCopy(stream->getMemoryBase(), stream->getLength());
    }
    return SkData::MakeFromStream(stream, stream->getLength());
}

rust::Box<::fontations_ffi::BridgeFontRef> make_bridge_font_ref(const SkData* fontData,
                                                                uint32_t index) {
    rust::Slice<const uint8_t> slice{fontData->bytes(), fontData->size()};
    return fontations_ffi::make_font_ref(slice, index);
}

static_assert(sizeof(fontations_ffi::SkiaDesignCoordinate) ==
                      sizeof(SkFontArguments::VariationPosition::Coordinate) &&
              sizeof(fontations_ffi::SkiaDesignCoordinate::axis) ==
                      sizeof(SkFontArguments::VariationPosition::Coordinate::axis) &&
              sizeof(fontations_ffi::SkiaDesignCoordinate::value) ==
                      sizeof(SkFontArguments::VariationPosition::Coordinate::value) &&
              offsetof(fontations_ffi::SkiaDesignCoordinate, axis) ==
                      offsetof(SkFontArguments::VariationPosition::Coordinate, axis) &&
              offsetof(fontations_ffi::SkiaDesignCoordinate, value) ==
                      offsetof(SkFontArguments::VariationPosition::Coordinate, value),
              "Struct fontations_ffi::SkiaDesignCoordinate must match "
              "SkFontArguments::VariationPosition::Coordinate.");

static_assert(sizeof(OptBackendsFontationsDesignCoord) ==
                      sizeof(SkFontArguments::VariationPosition::Coordinate),
              "OptBackendsFontationsDesignCoord layout must match Coordinate");

rust::Box<fontations_ffi::BridgeNormalizedCoords> make_normalized_coords(
        fontations_ffi::BridgeFontRef const& bridgeFontRef,
        const SkFontArguments::VariationPosition& variationPosition) {
    rust::Slice<const fontations_ffi::SkiaDesignCoordinate> coordinates(
            reinterpret_cast<const fontations_ffi::SkiaDesignCoordinate*>(
                    variationPosition.coordinates),
            variationPosition.coordinateCount);
    return resolve_into_normalized_coords(bridgeFontRef, coordinates);
}

SkMatrix SkMatrixFromFontationsTransform(const fontations_ffi::Transform& t) {
    float m9[9];
    skia_rs_opt_fontations_transform_to_skmatrix(t.xx, t.xy, t.yx, t.yy, t.dx, t.dy, m9);
    SkMatrix out;
    out.set9(m9);
    return out;
}

int32_t to_ffi_outline_format(fontations_ffi::OutlineFormat fmt) {
    switch (fmt) {
        case fontations_ffi::OutlineFormat::Glyf: return 1;
        case fontations_ffi::OutlineFormat::Cff:  return 2;
        case fontations_ffi::OutlineFormat::Cff2: return 3;
        default:                                  return 0;
    }
}

fontations_ffi::AutoHintingControl from_ffi_autohinting(int32_t raw) {
    switch (raw) {
        case 0: return fontations_ffi::AutoHintingControl::ForceOff;
        case 2: return fontations_ffi::AutoHintingControl::ForceForGlyf;
        case 3: return fontations_ffi::AutoHintingControl::ForceForGlyfAndCff;
        default: return fontations_ffi::AutoHintingControl::Fallback;
    }
}

}  // namespace

// ============================================================================
// 1. SkTypeface_Fontations
// ============================================================================

sk_sp<SkTypeface> SkTypeface_Make_Fontations(std::unique_ptr<SkStreamAsset> fontData,
                                             const SkFontArguments& args) {
    return SkTypeface_Fontations::MakeFromStream(std::move(fontData), args);
}

sk_sp<SkTypeface> SkTypeface_Make_Fontations(sk_sp<const SkData> fontData,
                                             const SkFontArguments& args) {
    return SkTypeface_Fontations::MakeFromData(std::move(fontData), args);
}

static_assert(
        sizeof(fontations_ffi::PaletteOverride) == sizeof(SkFontArguments::Palette::Override) &&
                sizeof(fontations_ffi::PaletteOverride::index) ==
                        sizeof(SkFontArguments::Palette::Override::index) &&
                sizeof(fontations_ffi::PaletteOverride::color_8888) ==
                        sizeof(SkFontArguments::Palette::Override::color),
        "Struct fontations_ffi::PaletteOverride must match SkFontArguments::Palette::Override.");

SkTypeface_Fontations::SkTypeface_Fontations(
        sk_sp<const SkData> fontData,
        const SkFontStyle& style,
        uint32_t ttcIndex,
        rust::Box<fontations_ffi::BridgeFontRef>&& fontRef,
        rust::Box<fontations_ffi::BridgeMappingIndex>&& mappingIndex,
        rust::Box<fontations_ffi::BridgeNormalizedCoords>&& normalizedCoords,
        rust::Box<fontations_ffi::BridgeOutlineCollection>&& outlines,
        rust::Box<fontations_ffi::BridgeGlyphStyles>&& glyphStyles,
        rust::Vec<uint32_t>&& palette)
        : SkTypeface(style, true)
        , fFontData(std::move(fontData))
        , fTtcIndex(ttcIndex)
        , fBridgeFontRef(std::move(fontRef))
        , fMappingIndex(std::move(mappingIndex))
        , fBridgeNormalizedCoords(std::move(normalizedCoords))
        , fOutlines(std::move(outlines))
        , fGlyphStyles(std::move(glyphStyles))
        , fPalette(std::move(palette)) {}

sk_sp<SkTypeface> SkTypeface_Fontations::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                        const SkFontArguments& args) {
    return MakeFromData(streamToData(stream), args);
}

sk_sp<SkTypeface> SkTypeface_Fontations::MakeFromData(sk_sp<const SkData> data,
                                                      const SkFontArguments& args) {
    uint32_t ttcIndex = args.getCollectionIndex() & 0xFFFF;
    rust::Box<fontations_ffi::BridgeFontRef> bridgeFontRef =
            make_bridge_font_ref(data.get(), ttcIndex);
    if (!fontations_ffi::font_ref_is_valid(*bridgeFontRef)) {
        return nullptr;
    }

    rust::Box<fontations_ffi::BridgeMappingIndex> mappingIndex =
            fontations_ffi::make_mapping_index(*bridgeFontRef);

    SkFontArguments::VariationPosition variationPosition = args.getVariationDesignPosition();
    std::unique_ptr<SkFontArguments::VariationPosition::Coordinate[]> concatenatedCoords = nullptr;
    if (args.getCollectionIndex() & 0xFFFF0000) {
        size_t numNamedInstanceCoords =
                fontations_ffi::coordinates_for_shifted_named_instance_index(
                        *bridgeFontRef,
                        args.getCollectionIndex(),
                        rust::cxxbridge1::Slice<fontations_ffi::SkiaDesignCoordinate>());
        concatenatedCoords.reset(
                new SkFontArguments::VariationPosition::Coordinate
                        [numNamedInstanceCoords + variationPosition.coordinateCount]);

        rust::cxxbridge1::Slice<fontations_ffi::SkiaDesignCoordinate> targetSlice(
                reinterpret_cast<fontations_ffi::SkiaDesignCoordinate*>(concatenatedCoords.get()),
                numNamedInstanceCoords);
        size_t retrievedNamedInstanceCoords =
                fontations_ffi::coordinates_for_shifted_named_instance_index(
                        *bridgeFontRef, args.getCollectionIndex(), targetSlice);
        if (numNamedInstanceCoords != retrievedNamedInstanceCoords) {
            return nullptr;
        }
        for (int i = 0; i < variationPosition.coordinateCount; ++i) {
            concatenatedCoords[numNamedInstanceCoords + i] = variationPosition.coordinates[i];
        }
        variationPosition.coordinateCount += numNamedInstanceCoords;
        variationPosition.coordinates = concatenatedCoords.get();
    }

    rust::Box<fontations_ffi::BridgeNormalizedCoords> normalizedCoords =
            make_normalized_coords(*bridgeFontRef, variationPosition);
    SkFontStyle style;
    fontations_ffi::BridgeFontStyle fontStyle;
    if (fontations_ffi::get_font_style(*bridgeFontRef, *normalizedCoords, fontStyle)) {
        style = SkFontStyle(fontStyle.weight,
                            fontStyle.width,
                            static_cast<SkFontStyle::Slant>(fontStyle.slant));
    }
    rust::Box<fontations_ffi::BridgeOutlineCollection> outlines =
            fontations_ffi::get_outline_collection(*bridgeFontRef);
    rust::Box<fontations_ffi::BridgeGlyphStyles> glyphStyles =
            fontations_ffi::get_bridge_glyph_styles();

    rust::Slice<const fontations_ffi::PaletteOverride> paletteOverrides(
            reinterpret_cast<const ::fontations_ffi::PaletteOverride*>(args.getPalette().overrides),
            args.getPalette().overrideCount);
    rust::Vec<uint32_t> palette =
            resolve_palette(*bridgeFontRef, args.getPalette().index, paletteOverrides);

    return sk_sp<SkTypeface>(new SkTypeface_Fontations(data,
                                                       style,
                                                       ttcIndex,
                                                       std::move(bridgeFontRef),
                                                       std::move(mappingIndex),
                                                       std::move(normalizedCoords),
                                                       std::move(outlines),
                                                       std::move(glyphStyles),
                                                       std::move(palette)));
}

namespace sk_fontations {

AxisWrapper::AxisWrapper(SkFontParameters::Variation::Axis axisArray[], size_t axisCount)
        : fAxisArray(axisArray), fAxisCount(axisCount) {}

bool AxisWrapper::populate_axis(
        size_t i, uint32_t axisTag, float min, float def, float max, bool hidden) {
    if (i >= fAxisCount) {
        return false;
    }
    SkFontParameters::Variation::Axis& axis = fAxisArray[i];
    axis.tag = axisTag;
    axis.min = min;
    axis.def = def;
    axis.max = max;
    axis.setHidden(hidden);
    return true;
}

size_t AxisWrapper::size() const { return fAxisCount; }

}  // namespace sk_fontations

int SkTypeface_Fontations::onGetUPEM() const {
    return fontations_ffi::units_per_em_or_zero(*fBridgeFontRef);
}

void SkTypeface_Fontations::onGetFamilyName(SkString* familyName) const {
    rust::String readFamilyName = fontations_ffi::family_name(*fBridgeFontRef);
    *familyName = SkString(readFamilyName.data(), readFamilyName.size());
}

bool SkTypeface_Fontations::onGetPostScriptName(SkString* postscriptName) const {
    rust::String readPsName;
    if (fontations_ffi::postscript_name(*fBridgeFontRef, readPsName)) {
        if (postscriptName) {
            *postscriptName = SkString(readPsName.data(), readPsName.size());
        }
        return true;
    }
    return false;
}

bool SkTypeface_Fontations::onGlyphMaskNeedsCurrentColor() const {
    fGlyphMasksMayNeedCurrentColorOnce([this] {
        static constexpr SkFourByteTag COLRTag = SkSetFourByteTag('C', 'O', 'L', 'R');
        fGlyphMasksMayNeedCurrentColor = this->getTableSize(COLRTag) > 0;
    });
    return fGlyphMasksMayNeedCurrentColor;
}

void SkTypeface_Fontations::onCharsToGlyphs(SkSpan<const SkUnichar> chars,
                                            SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(chars.size() == glyphs.size());
    rust::Slice<const uint32_t> codepointSlice{reinterpret_cast<const uint32_t*>(chars.data()),
                                               chars.size()};
    fontations_ffi::lookup_glyph_or_zero(
            *fBridgeFontRef, *fMappingIndex, codepointSlice, toSlice(glyphs));
}

int SkTypeface_Fontations::onCountGlyphs() const {
    return fontations_ffi::num_glyphs(*fBridgeFontRef);
}

void SkTypeface_Fontations::getGlyphToUnicodeMap(SkSpan<SkUnichar> codepointForGlyphMap) const {
    size_t numGlyphs = std::min(SkToSizeT(onCountGlyphs()), codepointForGlyphMap.size());
    rust::Slice<uint32_t> codepointForGlyphSlice{
            reinterpret_cast<uint32_t*>(codepointForGlyphMap.data()), numGlyphs};
    fontations_ffi::fill_glyph_to_unicode_map(*fBridgeFontRef, codepointForGlyphSlice);
}

void SkTypeface_Fontations::onFilterRec(SkScalerContextRec* rec) const {
    rec->useStrokeForFakeBold();
    rec->fFlags &= ~SkScalerContext::kGenA8FromLCD_Flag;
    uint8_t filtered = skia_rs_opt_fontations_filter_rec_hinting(
            static_cast<uint8_t>(rec->getHinting()),
            static_cast<uint8_t>(rec->fMaskFormat),
            rec->fPreSkewX,
            rec->fPost2x2[0][0], rec->fPost2x2[0][1],
            rec->fPost2x2[1][0], rec->fPost2x2[1][1]);
    rec->setHinting(static_cast<SkFontHinting>(filtered));
}

class SkrifaLocalizedStrings : public SkTypeface::LocalizedStrings {
public:
    SkrifaLocalizedStrings(
            rust::Box<::fontations_ffi::BridgeLocalizedStrings> bridge_localized_strings)
            : fBridgeLocalizedStrings(std::move(bridge_localized_strings)) {}
    bool next(SkTypeface::LocalizedString* localized_string) override {
        fontations_ffi::BridgeLocalizedName localizedName;
        if (!fontations_ffi::localized_name_next(*fBridgeLocalizedStrings, localizedName)) {
            return false;
        }
        localized_string->fString =
                SkString(localizedName.string.data(), localizedName.string.size());
        localized_string->fLanguage =
                SkString(localizedName.language.data(), localizedName.language.size());
        return true;
    }

private:
    rust::Box<::fontations_ffi::BridgeLocalizedStrings> fBridgeLocalizedStrings;
};

SkTypeface::LocalizedStrings* SkTypeface_Fontations::onCreateFamilyNameIterator() const {
    return new SkrifaLocalizedStrings(fontations_ffi::get_localized_strings(*fBridgeFontRef));
}

class SkFontationsScalerContext : public SkScalerContext {
public:
    SkFontationsScalerContext(const SkTypeface_Fontations& realTypeface,
                              const SkScalerContextEffects& effects,
                              const SkDescriptor* desc,
                              SkTypeface& proxyTypeface)
            : SkScalerContext(proxyTypeface, effects, desc)
            , fBridgeFontRef(realTypeface.getBridgeFontRef())
            , fBridgeNormalizedCoords(realTypeface.getBridgeNormalizedCoords())
            , fOutlines(realTypeface.getOutlines())
            , fGlyphStyles(realTypeface.getGlyphStyles())
            , fMappingIndex(realTypeface.getMappingIndex())
            , fPalette(realTypeface.getPalette())
            , fHintingInstance(fontations_ffi::no_hinting_instance()) {
        fRec.computeMatrices(
                SkScalerContextRec::PreMatrixScale::kVertical, &fScale, &fRemainingMatrix);

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
        constexpr bool kAndroidFramework = true;
#else
        constexpr bool kAndroidFramework = false;
#endif
        OptBackendsFontationsHintingPlan plan = skia_rs_opt_fontations_resolve_hinting_plan(
                this->isLinearMetrics(),
                SkToBool(fRec.fFlags & kForceAutohinting_Flag),
                kAndroidFramework,
                to_ffi_outline_format(fontations_ffi::outline_format(*fOutlines)),
                fontations_ffi::hinting_reliant(*fOutlines),
                static_cast<uint8_t>(fRec.fMaskFormat),
                static_cast<uint8_t>(fRec.getHinting()),
                SkToBool(fRec.fFlags & SkScalerContext::kLCD_Vertical_Flag));

        fDoLinearMetrics = plan.do_linear_metrics;
        switch (plan.instance_kind) {
            case 0:
                fHintingInstance = fontations_ffi::no_hinting_instance();
                break;
            case 1:
                fHintingInstance = fontations_ffi::make_mono_hinting_instance(
                        *fOutlines, fScale.y(), *fBridgeNormalizedCoords);
                break;
            default:
                fHintingInstance = fontations_ffi::make_hinting_instance(
                        *fOutlines,
                        *fGlyphStyles,
                        fScale.y(),
                        *fBridgeNormalizedCoords,
                        plan.do_light_hinting,
                        plan.do_lcd_antialiasing,
                        plan.lcd_orientation_vertical,
                        from_ffi_autohinting(plan.auto_hinting_control));
                break;
        }
    }

    std::optional<SkScalar> getContourHeightForLetter(SkUnichar letter) {
        SkGlyphID glyphId;
        rust::Slice<const uint32_t> codepointSlice{reinterpret_cast<const uint32_t*>(&letter), 1};
        rust::Slice<uint16_t> glyphSlice{reinterpret_cast<uint16_t*>(&glyphId), 1};
        fontations_ffi::lookup_glyph_or_zero(
                *fBridgeFontRef, *fMappingIndex, codepointSlice, glyphSlice);
        if (!glyphId) {
            return {};
        }
        fontations_ffi::BridgeScalerMetrics scalerMetrics;
        if (auto glyphPath = generatePathForGlyphId(
                    glyphId, fScale.y(), *fHintingInstance, scalerMetrics)) {
            return glyphPath->getBounds().height();
        }
        return {};
    }

    std::optional<SkPath> generatePathForGlyphId(
            uint16_t glyphId,
            float yScale,
            const fontations_ffi::BridgeHintingInstance& hintingInstance,
            fontations_ffi::BridgeScalerMetrics& scalerMetrics) {
        SkAutoMutexExclusive l(fPathMutex);
        SK_AT_SCOPE_EXIT(fontations_ffi::shrink_verbs_points_if_needed(fPathVerbs, fPathPoints));

        if (!fontations_ffi::get_path_verbs_points(*fOutlines,
                                                   glyphId,
                                                   yScale,
                                                   *fBridgeNormalizedCoords,
                                                   hintingInstance,
                                                   fPathVerbs,
                                                   fPathPoints,
                                                   scalerMetrics)) {
            return {};
        }
        return SkPath::Make(
                {reinterpret_cast<const SkPoint*>(fPathPoints.data()), fPathPoints.size()},
                fPathVerbs,
                {},
                SkPathFillType::kWinding);
    }

protected:
    struct ScalerContextBits {
        using value_type = uint16_t;
        static const constexpr value_type PATH = 1;
        static const constexpr value_type COLRv0 = 2;
        static const constexpr value_type COLRv1 = 3;
        static const constexpr value_type BITMAP = 4;
    };

    GlyphMetrics generateMetrics(const SkGlyph& glyph, SkArenaAlloc*) override {
        GlyphMetrics mx(glyph.maskFormat());

        bool has_colrv1_glyph = false;
        bool has_colrv0_glyph = false;
        bool has_bitmap_glyph = false;
        if (fontations_ffi::has_any_color_table(*fBridgeFontRef)) {
            has_colrv1_glyph =
                    fontations_ffi::has_colrv1_glyph(*fBridgeFontRef, glyph.getGlyphID());
            has_colrv0_glyph =
                    fontations_ffi::has_colrv0_glyph(*fBridgeFontRef, glyph.getGlyphID());
            has_bitmap_glyph =
                    fontations_ffi::has_bitmap_glyph(*fBridgeFontRef, glyph.getGlyphID());
        }

        std::optional<rust::cxxbridge1::Box<fontations_ffi::BridgeBitmapGlyph>> bitmapGlyph;
        if (has_bitmap_glyph) {
            const bool hasOutlineGlyph = fontations_ffi::outline_format(*fOutlines) !=
                                         fontations_ffi::OutlineFormat::NoOutlines;
            bitmapGlyph =
                    fontations_ffi::bitmap_glyph(*fBridgeFontRef, glyph.getGlyphID(), fScale.y());
            has_bitmap_glyph = skia_rs_opt_fontations_should_use_bitmap(
                    hasOutlineGlyph,
                    fontations_ffi::has_alpha_mask(**bitmapGlyph),
                    !fontations_ffi::png_data(**bitmapGlyph).empty(),
                    SkToBool(fRec.fFlags & SkScalerContext::kEmbeddedBitmapText_Flag),
                    fontations_ffi::bitmap_metrics(**bitmapGlyph).ppem_y,
                    fScale.y());
        }

        bool doLinearMetrics = fDoLinearMetrics;
        if (has_bitmap_glyph) {
            doLinearMetrics = false;
        }
        if (has_colrv0_glyph || has_colrv1_glyph) {
            doLinearMetrics = true;
        }

        float x_advance = fontations_ffi::unhinted_advance_width_or_zero(
                *fBridgeFontRef, fScale.y(), *fBridgeNormalizedCoords, glyph.getGlyphID());
        if (!doLinearMetrics) {
            fontations_ffi::BridgeScalerMetrics scalerMetrics;
            if (auto generatedPath = generatePathImpl(glyph.getGlyphID(), scalerMetrics)) {
                mx.generatedPath = std::move(*generatedPath);
                x_advance = skia_rs_opt_fontations_resolve_glyph_advance(
                        x_advance,
                        scalerMetrics.has_adjusted_advance,
                        scalerMetrics.adjusted_advance);
            }
        }
        mx.advance = fRemainingMatrix.mapPoint({x_advance, 0});

        if (has_colrv1_glyph || has_colrv0_glyph) {
            mx.extraBits = has_colrv1_glyph ? ScalerContextBits::COLRv1 : ScalerContextBits::COLRv0;
            mx.maskFormat = SkMask::kARGB32_Format;
            mx.neverRequestPath = true;

            fontations_ffi::ClipBox clipBox;
            if (has_colrv1_glyph && fontations_ffi::get_colrv1_clip_box(*fBridgeFontRef,
                                                                        *fBridgeNormalizedCoords,
                                                                        glyph.getGlyphID(),
                                                                        fScale.y(),
                                                                        clipBox)) {
                SkRect boundsRect = SkRect::MakeLTRB(
                        clipBox.x_min, -clipBox.y_max, clipBox.x_max, -clipBox.y_min);
                if (!fRemainingMatrix.isIdentity()) {
                    boundsRect = fRemainingMatrix.mapRect(boundsRect);
                }
                boundsRect.roundOut(&mx.bounds);
            } else {
                uint16_t upem = fontations_ffi::units_per_em_or_zero(*fBridgeFontRef);
                if (upem == 0) {
                    mx.bounds = SkRect::MakeEmpty();
                } else {
                    SkMatrix fullTransform = fRec.getSingleMatrix();
                    fullTransform.preScale(1.f / upem, 1.f / upem);
                    sk_fontations::BoundsPainter boundsPainter(*this, fullTransform, upem);
                    bool result = fontations_ffi::draw_colr_glyph(*fBridgeFontRef,
                                                                  *fBridgeNormalizedCoords,
                                                                  glyph.getGlyphID(),
                                                                  boundsPainter);
                    if (result) {
                        boundsPainter.getBoundingBox().roundOut(&mx.bounds);
                    } else {
                        mx.bounds = SkRect::MakeEmpty();
                    }
                }
            }
        } else if (has_bitmap_glyph) {
            mx.neverRequestPath = true;
            mx.extraBits = ScalerContextBits::BITMAP;
            SkASSERT(bitmapGlyph.has_value());
            rust::cxxbridge1::Box<fontations_ffi::BridgeBitmapGlyph> bitmap_glyph =
                    std::move(*bitmapGlyph);
            const fontations_ffi::BitmapMetrics bitmapMetrics =
                    fontations_ffi::bitmap_metrics(*bitmap_glyph);

            SkRect bounds;
            rust::cxxbridge1::Slice<const uint8_t> png_data =
                    fontations_ffi::png_data(*bitmap_glyph);
            if (!png_data.empty()) {
                mx.maskFormat = SkMask::kARGB32_Format;
                sk_sp<SkImage> img = SkImages::DeferredFromEncodedData(
                        SkData::MakeWithoutCopy(png_data.data(), png_data.size()));
                if (!img) {
                    check_png();
                    return mx;
                }
                bounds = SkRect::Make(img->imageInfo().bounds());
            } else if (fontations_ffi::has_alpha_mask(*bitmap_glyph)) {
                mx.maskFormat = SkMask::kA8_Format;
                fontations_ffi::AlphaBitmapSize size =
                        fontations_ffi::alpha_mask_size(*bitmap_glyph);
                if (size.width == 0 || size.height == 0) {
                    return mx;
                }
                bounds = SkRect::MakeWH(size.width, size.height);
            } else {
                return mx;
            }

            float rem9[9], out9[9];
            fRemainingMatrix.get9(rem9);
            skia_rs_opt_fontations_bitmap_glyph_matrix(
                    rem9,
                    fScale.y(),
                    fontations_ffi::units_per_em_or_zero(*fBridgeFontRef),
                    bitmapMetrics.ppem_y,
                    bitmapMetrics.bearing_x,
                    bitmapMetrics.bearing_y,
                    bitmapMetrics.inner_bearing_x,
                    bitmapMetrics.inner_bearing_y,
                    bitmapMetrics.placement_origin_bottom_left,
                    bounds.height(),
                    this->isSubpixel(),
                    SkFixedToScalar(glyph.getSubXFixed()),
                    SkFixedToScalar(glyph.getSubYFixed()),
                    out9);
            SkMatrix matrix;
            matrix.set9(out9);
            matrix.mapRect(&bounds);
            mx.bounds = SkRect::Make(bounds.roundOut());
            if (SkIsFinite(bitmapMetrics.advance)) {
                mx.advance = matrix.mapVector(bitmapMetrics.advance, 0);
            }
        } else {
            mx.extraBits = ScalerContextBits::PATH;
            mx.computeFromPath = true;
        }
        return mx;
    }

    void generateBitmapImage(const SkGlyph& glyph, void* imageBuffer) {
        rust::cxxbridge1::Box<fontations_ffi::BridgeBitmapGlyph> bitmap_glyph =
                fontations_ffi::bitmap_glyph(*fBridgeFontRef, glyph.getGlyphID(), fScale.y());

        sk_sp<SkImage> srcImage;
        if (glyph.maskFormat() == SkMask::kARGB32_Format) {
            rust::cxxbridge1::Slice<const uint8_t> png_data =
                    fontations_ffi::png_data(*bitmap_glyph);
            SkASSERT(png_data.size());
            srcImage = SkImages::DeferredFromEncodedData(
                    SkData::MakeWithoutCopy(png_data.data(), png_data.size()));
            if (!srcImage) {
                check_png();
                return;
            }
        } else if (glyph.maskFormat() == SkMask::kA8_Format) {
            rust::cxxbridge1::Slice<const uint8_t> alpha_data =
                    fontations_ffi::alpha_mask_data(*bitmap_glyph);
            fontations_ffi::AlphaBitmapSize size = fontations_ffi::alpha_mask_size(*bitmap_glyph);
            if (alpha_data.empty() || size.width == 0 || size.height == 0) {
                return;
            }
            SkBitmap srcBitmap;
            srcBitmap.installPixels(SkImageInfo::MakeA8(size.width, size.height),
                                    const_cast<uint8_t*>(alpha_data.data()), size.width);
            srcImage = srcBitmap.asImage();
        }
        if (!srcImage) {
            return;
        }

        SkBitmap dstBitmap;
        if (glyph.maskFormat() == SkMask::kARGB32_Format) {
            dstBitmap.installPixels(
                    SkImageInfo::Make(
                            glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
                    imageBuffer, glyph.rowBytes());
        } else if (glyph.maskFormat() == SkMask::kA8_Format) {
            dstBitmap.installPixels(
                    SkImageInfo::MakeA8(glyph.width(), glyph.height()),
                    imageBuffer, glyph.rowBytes());
        }

        SkCanvas canvas(dstBitmap);
        canvas.translate(-glyph.left(), -glyph.top());
        canvas.clear(SK_ColorTRANSPARENT);

        const fontations_ffi::BitmapMetrics bitmapMetrics =
                fontations_ffi::bitmap_metrics(*bitmap_glyph);
        float rem9[9], out9[9];
        fRemainingMatrix.get9(rem9);
        skia_rs_opt_fontations_bitmap_glyph_matrix(
                rem9,
                fScale.y(),
                fontations_ffi::units_per_em_or_zero(*fBridgeFontRef),
                bitmapMetrics.ppem_y,
                bitmapMetrics.bearing_x,
                bitmapMetrics.bearing_y,
                bitmapMetrics.inner_bearing_x,
                bitmapMetrics.inner_bearing_y,
                bitmapMetrics.placement_origin_bottom_left,
                static_cast<float>(srcImage->height()),
                this->isSubpixel(),
                SkFixedToScalar(glyph.getSubXFixed()),
                SkFixedToScalar(glyph.getSubYFixed()),
                out9);
        SkMatrix matrix;
        matrix.set9(out9);
        canvas.concat(matrix);

        SkSamplingOptions sampling(SkFilterMode::kLinear, SkMipmapMode::kNearest);
        canvas.drawImage(srcImage, 0, 0, sampling);
    }

    void generateImage(const SkGlyph& glyph, void* imageBuffer) override {
        ScalerContextBits::value_type format = glyph.extraBits();
        if (format == ScalerContextBits::PATH) {
            this->generateImageFromPath(glyph, imageBuffer);
        } else if (format == ScalerContextBits::COLRv1 || format == ScalerContextBits::COLRv0) {
            SkASSERT(glyph.maskFormat() == SkMask::kARGB32_Format);
            SkBitmap dstBitmap;
            dstBitmap.installPixels(
                    SkImageInfo::Make(
                            glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
                    imageBuffer,
                    glyph.rowBytes());
            SkCanvas canvas(dstBitmap);
            if constexpr (kSkShowTextBlitCoverage) {
                canvas.clear(0x33FF0000);
            } else {
                canvas.clear(SK_ColorTRANSPARENT);
            }
            canvas.translate(-glyph.left(), -glyph.top());
            drawCOLRGlyph(glyph, fRec.fForegroundColor, &canvas);
        } else if (format == ScalerContextBits::BITMAP) {
            generateBitmapImage(glyph, imageBuffer);
        } else {
            SK_ABORT("Bad format");
        }
    }

    std::optional<GeneratedPath> generatePathImpl(
            SkGlyphID glyphId, fontations_ffi::BridgeScalerMetrics& scalerMetrics) {
        if (auto path = generatePathForGlyphId(
                    glyphId, fScale.y(), *fHintingInstance, scalerMetrics)) {
            if (auto newpath = path->tryMakeTransform(fRemainingMatrix)) {
                return {{*newpath, !fRemainingMatrix.isIdentity()}};
            }
        }
        return {};
    }

    std::optional<GeneratedPath> generatePath(const SkGlyph& glyph) override {
        SkASSERT(glyph.extraBits() == ScalerContextBits::PATH);
        fontations_ffi::BridgeScalerMetrics scalerMetrics;
        return generatePathImpl(glyph.getGlyphID(), scalerMetrics);
    }

    bool drawCOLRGlyph(const SkGlyph& glyph, SkColor foregroundColor, SkCanvas* canvas) {
        uint16_t upem = fontations_ffi::units_per_em_or_zero(*fBridgeFontRef);
        if (upem == 0) {
            return false;
        }
        SkMatrix scalerMatrix = fRec.getSingleMatrix();
        SkAutoCanvasRestore autoRestore(canvas, true);
        scalerMatrix.preConcat(SkMatrix::Scale(1.f / upem, 1.f / upem));
        canvas->concat(scalerMatrix);
        sk_fontations::ColorPainter colorPainter(*this, *canvas, fPalette, foregroundColor,
                                                 SkMask::kBW_Format != fRec.fMaskFormat, upem);
        return fontations_ffi::draw_colr_glyph(
                *fBridgeFontRef, *fBridgeNormalizedCoords, glyph.getGlyphID(), colorPainter);
    }

    sk_sp<SkDrawable> generateDrawable(const SkGlyph& glyph) override {
        struct GlyphDrawable : public SkDrawable {
            SkFontationsScalerContext* fSelf;
            SkGlyph fGlyph;
            GlyphDrawable(SkFontationsScalerContext* self, const SkGlyph& glyph)
                    : fSelf(self), fGlyph(glyph) {}
            SkRect onGetBounds() override { return fGlyph.rect(); }
            size_t onApproximateBytesUsed() override { return sizeof(GlyphDrawable); }
        };
        struct ColrGlyphDrawable : public GlyphDrawable {
            using GlyphDrawable::GlyphDrawable;
            void onDraw(SkCanvas* canvas) override {
                fSelf->drawCOLRGlyph(fGlyph, fSelf->fRec.fForegroundColor, canvas);
            }
        };
        ScalerContextBits::value_type format = glyph.extraBits();
        if (format == ScalerContextBits::COLRv1 || format == ScalerContextBits::COLRv0) {
            return sk_sp<SkDrawable>(new ColrGlyphDrawable(this, glyph));
        }
        return nullptr;
    }

    void generateFontMetrics(SkFontMetrics* out_metrics) override {
        fontations_ffi::Metrics metrics = fontations_ffi::get_skia_metrics(
                *fBridgeFontRef, fScale.y(), *fBridgeNormalizedCoords);

        std::optional<SkScalar> hHeight;
        if (!metrics.cap_height) {
            hHeight = getContourHeightForLetter('H');
        }
        std::optional<SkScalar> xHeight;
        if (!metrics.x_height) {
            xHeight = getContourHeightForLetter('x');
        }
        bool hasFvar = fontations_ffi::table_data(*fBridgeFontRef,
                                                  SkSetFourByteTag('f', 'v', 'a', 'r'),
                                                  0,
                                                  rust::Slice<uint8_t>()) != 0;

        OptBackendsFontationsRawMetrics raw{
                metrics.top, metrics.ascent, metrics.descent, metrics.bottom,
                metrics.leading, metrics.avg_char_width, metrics.max_char_width,
                metrics.x_min, metrics.x_max, metrics.x_height, metrics.cap_height,
                metrics.underline_position, metrics.underline_thickness,
                metrics.strikeout_position, metrics.strikeout_thickness,
        };
        OptBackendsFontationsConvMetrics conv{};
        skia_rs_opt_fontations_convert_font_metrics(
                &raw, hasFvar,
                hHeight.has_value(), hHeight.value_or(0.0f),
                xHeight.has_value(), xHeight.value_or(0.0f),
                &conv);

        out_metrics->fFlags = conv.flags;
        out_metrics->fTop = conv.top;
        out_metrics->fAscent = conv.ascent;
        out_metrics->fDescent = conv.descent;
        out_metrics->fBottom = conv.bottom;
        out_metrics->fLeading = conv.leading;
        out_metrics->fAvgCharWidth = conv.avg_char_width;
        out_metrics->fMaxCharWidth = conv.max_char_width;
        out_metrics->fXMin = conv.x_min;
        out_metrics->fXMax = conv.x_max;
        out_metrics->fXHeight = conv.x_height;
        out_metrics->fCapHeight = conv.cap_height;
        out_metrics->fUnderlineThickness = conv.underline_thickness;
        out_metrics->fUnderlinePosition = conv.underline_position;
        out_metrics->fStrikeoutThickness = conv.strikeout_thickness;
        out_metrics->fStrikeoutPosition = conv.strikeout_position;
    }

private:
    SkVector fScale;
    SkMatrix fRemainingMatrix;
    sk_sp<SkData> fFontData = nullptr;
    const raw_ref<const fontations_ffi::BridgeFontRef> fBridgeFontRef;
    const raw_ref<const fontations_ffi::BridgeNormalizedCoords> fBridgeNormalizedCoords;
    const raw_ref<const fontations_ffi::BridgeOutlineCollection> fOutlines;
    const raw_ref<const fontations_ffi::BridgeGlyphStyles> fGlyphStyles;
    const raw_ref<const fontations_ffi::BridgeMappingIndex> fMappingIndex;
    const SkSpan<const SkColor> fPalette;
    rust::Box<fontations_ffi::BridgeHintingInstance> fHintingInstance;
    bool fDoLinearMetrics = false;
    SkMutex fPathMutex;
    rust::Vec<uint8_t> fPathVerbs;
    rust::Vec<fontations_ffi::FfiPoint> fPathPoints;

    friend class sk_fontations::ColorPainter;
};

std::unique_ptr<SkStreamAsset> SkTypeface_Fontations::onOpenStream(int* ttcIndex) const {
    *ttcIndex = fTtcIndex;
    return std::make_unique<SkMemoryStream>(fFontData);
}

sk_sp<SkTypeface> SkTypeface_Fontations::onMakeClone(const SkFontArguments& args) const {
    if (fTtcIndex != SkTo<uint32_t>(args.getCollectionIndex())) {
        return sk_ref_sp(this);
    }

    int numAxes = onGetVariationDesignPosition({});
    auto fusedDesignPosition =
            std::make_unique<SkFontArguments::VariationPosition::Coordinate[]>(numAxes);
    int retrievedAxes = onGetVariationDesignPosition({fusedDesignPosition.get(), (size_t)numAxes});
    if (numAxes != retrievedAxes) {
        return nullptr;
    }

    const SkFontArguments::VariationPosition& argPosition = args.getVariationDesignPosition();
    skia_rs_opt_fontations_fuse_variation_coords(
            reinterpret_cast<OptBackendsFontationsDesignCoord*>(fusedDesignPosition.get()),
            static_cast<size_t>(numAxes),
            reinterpret_cast<const OptBackendsFontationsDesignCoord*>(argPosition.coordinates),
            static_cast<size_t>(argPosition.coordinateCount));

    SkFontArguments fusedArgs;
    fusedArgs.setCollectionIndex(fTtcIndex);
    fusedArgs.setVariationDesignPosition({fusedDesignPosition.get(), SkToInt(numAxes)});
    fusedArgs.setPalette(args.getPalette());

    rust::cxxbridge1::Box<fontations_ffi::BridgeNormalizedCoords> normalized_args =
            make_normalized_coords(*fBridgeFontRef, fusedArgs.getVariationDesignPosition());
    if (!fontations_ffi::normalized_coords_equal(*normalized_args, *fBridgeNormalizedCoords)) {
        return MakeFromData(fFontData, fusedArgs);
    }

    rust::Slice<const fontations_ffi::PaletteOverride> argPaletteOverrides(
            reinterpret_cast<const fontations_ffi::PaletteOverride*>(args.getPalette().overrides),
            args.getPalette().overrideCount);
    rust::Vec<uint32_t> newPalette =
            resolve_palette(*fBridgeFontRef, args.getPalette().index, argPaletteOverrides);

    if (fPalette.size() != newPalette.size() ||
        memcmp(fPalette.data(), newPalette.data(), fPalette.size() * sizeof(fPalette[0]))) {
        return MakeFromData(fFontData, fusedArgs);
    }
    return sk_ref_sp(this);
}

std::unique_ptr<SkScalerContext> SkTypeface_Fontations::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    return this->onCreateScalerContextAsProxyTypeface(effects, desc, nullptr);
}

std::unique_ptr<SkScalerContext> SkTypeface_Fontations::onCreateScalerContextAsProxyTypeface(
        const SkScalerContextEffects& effects,
        const SkDescriptor* desc,
        SkTypeface* proxyTypeface) const {
    return std::make_unique<SkFontationsScalerContext>(
            *this,
            effects,
            desc,
            proxyTypeface ? *proxyTypeface : *const_cast<SkTypeface_Fontations*>(this));
}

std::unique_ptr<SkAdvancedTypefaceMetrics> SkTypeface_Fontations::onGetAdvancedMetrics() const {
    std::unique_ptr<SkAdvancedTypefaceMetrics> info(new SkAdvancedTypefaceMetrics);

    bool hasFvar = fontations_ffi::table_data(
                           *fBridgeFontRef, SkSetFourByteTag('f', 'v', 'a', 'r'), 0,
                           rust::Slice<uint8_t>()) != 0;
    bool isItalic = false;
    fontations_ffi::BridgeFontStyle fontStyle;
    if (fontations_ffi::get_font_style(*fBridgeFontRef, *fBridgeNormalizedCoords, fontStyle)) {
        isItalic = (fontStyle.slant == SkFontStyle::Slant::kItalic_Slant);
    }

    OptBackendsFontationsAdvBits bits = skia_rs_opt_fontations_advanced_metrics_bits(
            fontations_ffi::is_embeddable(*fBridgeFontRef),
            fontations_ffi::is_subsettable(*fBridgeFontRef),
            hasFvar,
            to_ffi_outline_format(fontations_ffi::outline_format(*fOutlines)),
            fontations_ffi::is_fixed_pitch(*fBridgeFontRef),
            isItalic,
            fontations_ffi::is_serif_style(*fBridgeFontRef),
            fontations_ffi::is_script_style(*fBridgeFontRef));

    info->fFlags = static_cast<SkAdvancedTypefaceMetrics::FontFlags>(bits.flags);
    info->fType = static_cast<SkAdvancedTypefaceMetrics::FontType>(bits.font_type);
    info->fStyle = static_cast<SkAdvancedTypefaceMetrics::StyleFlags>(bits.style);

    fontations_ffi::Metrics metrics =
            fontations_ffi::get_unscaled_metrics(*fBridgeFontRef, *fBridgeNormalizedCoords);
    info->fAscent = metrics.ascent;
    info->fDescent = metrics.descent;
    info->fCapHeight = metrics.cap_height;
    info->fBBox = SkIRect::MakeLTRB((int32_t)metrics.x_min,
                                    (int32_t)metrics.top,
                                    (int32_t)metrics.x_max,
                                    (int32_t)metrics.bottom);
    info->fItalicAngle = fontations_ffi::italic_angle(*fBridgeFontRef);
    return info;
}

void SkTypeface_Fontations::onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const {
    SkString familyName;
    onGetFamilyName(&familyName);
    desc->setFamilyName(familyName.c_str());
    desc->setStyle(this->fontStyle());
    desc->setFactoryId(FactoryId);
    desc->setPaletteIndex(0);
    SkSpan<const SkColor> palette = getPalette();
    size_t paletteOverrideCount = palette.size();
    auto overrides = desc->setPaletteEntryOverrides(paletteOverrideCount);
    for (size_t i = 0; i < paletteOverrideCount; ++i) {
        overrides[i] = {(uint16_t)i, palette[i]};
    }
    *serialize = true;
}

size_t SkTypeface_Fontations::onGetTableData(SkFontTableTag tag,
                                             size_t offset,
                                             size_t length,
                                             void* data) const {
    rust::Slice<uint8_t> dataSlice;
    if (data) {
        dataSlice = rust::Slice<uint8_t>(reinterpret_cast<uint8_t*>(data), length);
    }
    size_t copied = fontations_ffi::table_data(*fBridgeFontRef, tag, offset, dataSlice);
    return std::min(copied, length);
}

int SkTypeface_Fontations::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    uint16_t numTables = fontations_ffi::table_tags(*fBridgeFontRef, rust::Slice<uint32_t>());
    if (tags.empty()) {
        return numTables;
    }
    const size_t n = std::min<size_t>(numTables, tags.size());
    return fontations_ffi::table_tags(*fBridgeFontRef, toSlice(tags.first(n)));
}

int SkTypeface_Fontations::onGetVariationDesignPosition(
        SkSpan<SkFontArguments::VariationPosition::Coordinate> coordinates) const {
    rust::Slice<fontations_ffi::SkiaDesignCoordinate> copyToCoordinates;
    if (!coordinates.empty()) {
        copyToCoordinates = rust::Slice<fontations_ffi::SkiaDesignCoordinate>(
                reinterpret_cast<fontations_ffi::SkiaDesignCoordinate*>(coordinates.data()),
                coordinates.size());
    }
    return fontations_ffi::variation_position(*fBridgeNormalizedCoords, copyToCoordinates);
}

int SkTypeface_Fontations::onGetVariationDesignParameters(
        SkSpan<SkFontParameters::Variation::Axis> parameters) const {
    sk_fontations::AxisWrapper axisWrapper(parameters.data(), parameters.size());
    return fontations_ffi::populate_axes(*fBridgeFontRef, axisWrapper);
}

// ============================================================================
// 2. COLR v1 ColorPainter & BoundsPainter
// ============================================================================

namespace sk_fontations {

namespace {

SkColor4f resolveColor(const SkSpan<const SkColor>& palette,
                       SkColor foregroundColor,
                       uint16_t paletteIndex,
                       float alpha) {
    float rgba[4];
    skia_rs_opt_fontations_resolve_palette_color(
            palette.data(), palette.size(), foregroundColor, paletteIndex, alpha, rgba);
    return {rgba[0], rgba[1], rgba[2], rgba[3]};
}

void populateStopsAndColors(std::vector<SkScalar>& dest_stops,
                            std::vector<SkColor4f>& dest_colors,
                            const SkSpan<const SkColor>& palette,
                            SkColor foregroundColor,
                            fontations_ffi::BridgeColorStops& color_stops) {
    size_t num_color_stops = fontations_ffi::num_color_stops(color_stops);
    dest_stops.reserve(num_color_stops);
    dest_colors.reserve(num_color_stops);
    fontations_ffi::ColorStop color_stop;
    while (fontations_ffi::next_color_stop(color_stops, color_stop)) {
        dest_stops.push_back(color_stop.stop);
        dest_colors.push_back(
                resolveColor(palette, foregroundColor, color_stop.palette_index, color_stop.alpha));
    }
}

SkBlendMode ToSkBlendMode(uint16_t colrV1CompositeMode) {
    return static_cast<SkBlendMode>(skia_rs_opt_fontations_colr_blend_mode(colrV1CompositeMode));
}

SkTileMode ToSkTileMode(uint8_t extendMode) {
    return static_cast<SkTileMode>(skia_rs_opt_fontations_colr_tile_mode(extendMode));
}

}  // namespace

ColorPainter::ColorPainter(SkFontationsScalerContext& scaler_context,
                           SkCanvas& canvas,
                           SkSpan<const SkColor> palette,
                           SkColor foregroundColor,
                           bool antialias,
                           uint16_t upem)
        : fScalerContext(scaler_context)
        , fCanvas(canvas)
        , fPalette(palette)
        , fForegroundColor(foregroundColor)
        , fAntialias(antialias)
        , fUpem(upem) {}

void ColorPainter::push_transform(const fontations_ffi::Transform& transform_arg) {
    fCanvas.save();
    fCanvas.concat(SkMatrixFromFontationsTransform(transform_arg));
}

void ColorPainter::pop_transform() { fCanvas.restore(); }

void ColorPainter::push_clip_glyph(uint16_t glyph_id) {
    fCanvas.save();
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    auto path = fScalerContext.generatePathForGlyphId(
            glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics);
    fCanvas.clipPath(path.has_value() ? *path : SkPath(), fAntialias);
}

void ColorPainter::push_clip_rectangle(float x_min, float y_min, float x_max, float y_max) {
    fCanvas.save();
    fCanvas.clipRect(SkRect::MakeLTRB(x_min, -y_min, x_max, -y_max), fAntialias);
}

void ColorPainter::pop_clip() { fCanvas.restore(); }

void ColorPainter::configure_solid_paint(uint16_t palette_index, float alpha, SkPaint& paint) {
    paint.setAntiAlias(fAntialias);
    paint.setShader(nullptr);
    paint.setColor(resolveColor(fPalette, fForegroundColor, palette_index, alpha));
}

void ColorPainter::fill_solid(uint16_t palette_index, float alpha) {
    SkPaint paint;
    configure_solid_paint(palette_index, alpha, paint);
    fCanvas.drawPaint(paint);
}

void ColorPainter::fill_glyph_solid(uint16_t glyph_id, uint16_t palette_index, float alpha) {
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    if (auto path = fScalerContext.generatePathForGlyphId(
                glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics)) {
        SkPaint paint;
        configure_solid_paint(palette_index, alpha, paint);
        fCanvas.drawPath(*path, paint);
    }
}

void ColorPainter::configure_linear_paint(const fontations_ffi::FillLinearParams& linear_params,
                                          fontations_ffi::BridgeColorStops& bridge_stops,
                                          uint8_t extend_mode,
                                          SkPaint& paint,
                                          SkMatrix* paintTransform) {
    paint.setAntiAlias(fAntialias);
    std::vector<SkScalar> stops;
    std::vector<SkColor4f> colors;
    populateStopsAndColors(stops, colors, fPalette, fForegroundColor, bridge_stops);
    if (stops.size() == 1) {
        paint.setColor(colors[0]);
        return;
    }

    SkPoint linePositions[2] = {
            SkPoint::Make(SkFloatToScalar(linear_params.x0), -SkFloatToScalar(linear_params.y0)),
            SkPoint::Make(SkFloatToScalar(linear_params.x1), -SkFloatToScalar(linear_params.y1))};
    SkTileMode tileMode = ToSkTileMode(extend_mode);
    sk_sp<SkShader> shader(SkShaders::LinearGradient(
            linePositions,
            {{colors, stops, tileMode},
             SkGradient::Interpolation{SkGradient::Interpolation::InPremul::kNo,
                                       SkGradient::Interpolation::ColorSpace::kSRGB,
                                       SkGradient::Interpolation::HueMethod::kShorter}},
            paintTransform));
    SkASSERT(shader);
    paint.setColor(SK_ColorBLACK);
    paint.setShader(shader);
}

void ColorPainter::fill_linear(const fontations_ffi::FillLinearParams& linear_params,
                               fontations_ffi::BridgeColorStops& bridge_stops,
                               uint8_t extend_mode) {
    SkPaint paint;
    configure_linear_paint(linear_params, bridge_stops, extend_mode, paint);
    fCanvas.drawPaint(paint);
}

void ColorPainter::fill_glyph_linear(uint16_t glyph_id,
                                     const fontations_ffi::Transform& transform,
                                     const fontations_ffi::FillLinearParams& linear_params,
                                     fontations_ffi::BridgeColorStops& bridge_stops,
                                     uint8_t extend_mode) {
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    if (auto path = fScalerContext.generatePathForGlyphId(
                glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics)) {
        SkPaint paint;
        SkMatrix paintTransform = SkMatrixFromFontationsTransform(transform);
        configure_linear_paint(linear_params, bridge_stops, extend_mode, paint, &paintTransform);
        fCanvas.drawPath(*path, paint);
    }
}

void ColorPainter::configure_radial_paint(
        const fontations_ffi::FillRadialParams& fill_radial_params,
        fontations_ffi::BridgeColorStops& bridge_stops,
        uint8_t extend_mode,
        SkPaint& paint,
        SkMatrix* paintTransform) {
    paint.setAntiAlias(fAntialias);

    std::vector<SkScalar> stops;
    std::vector<SkColor4f> colors;
    populateStopsAndColors(stops, colors, fPalette, fForegroundColor, bridge_stops);
    if (stops.size() == 1) {
        paint.setColor(colors[0]);
        fCanvas.drawPaint(paint);
        return;
    }

    SkTileMode tileMode = ToSkTileMode(extend_mode);
    OptBackendsFontationsRadialPrepared* prep = skia_rs_opt_fontations_prepare_radial(
            fill_radial_params.x0, -fill_radial_params.y0, fill_radial_params.r0,
            fill_radial_params.x1, -fill_radial_params.y1, fill_radial_params.r1,
            static_cast<uint8_t>(tileMode),
            stops.data(),
            reinterpret_cast<const OptBackendsFontationsColor4f*>(colors.data()),
            stops.size());
    SK_AT_SCOPE_EXIT(skia_rs_opt_fontations_radial_destroy(prep));

    bool transparentNoop = false;
    SkPoint start{}, end{};
    float startRadius = 0.0f, endRadius = 0.0f;
    size_t stopCount = 0;
    skia_rs_opt_fontations_radial_header(
            prep, &transparentNoop,
            &start.fX, &start.fY, &startRadius,
            &end.fX, &end.fY, &endRadius,
            &stopCount);
    if (transparentNoop) {
        paint.setColor(SK_ColorTRANSPARENT);
        return;
    }
    stops.resize(stopCount);
    colors.resize(stopCount);
    skia_rs_opt_fontations_radial_copy_stops(
            prep, stops.data(),
            reinterpret_cast<OptBackendsFontationsColor4f*>(colors.data()),
            stopCount);

    paint.setColor(SK_ColorBLACK);
    paint.setShader(SkShaders::TwoPointConicalGradient(
            start, startRadius, end, endRadius,
            {{colors, stops, tileMode},
             SkGradient::Interpolation{SkGradient::Interpolation::InPremul::kNo,
                                       SkGradient::Interpolation::ColorSpace::kSRGB,
                                       SkGradient::Interpolation::HueMethod::kShorter}},
            paintTransform));
}

void ColorPainter::fill_radial(const fontations_ffi::FillRadialParams& fill_radial_params,
                               fontations_ffi::BridgeColorStops& bridge_stops,
                               uint8_t extend_mode) {
    SkPaint paint;
    configure_radial_paint(fill_radial_params, bridge_stops, extend_mode, paint);
    fCanvas.drawPaint(paint);
}

void ColorPainter::fill_glyph_radial(uint16_t glyph_id,
                                     const fontations_ffi::Transform& transform,
                                     const fontations_ffi::FillRadialParams& fill_radial_params,
                                     fontations_ffi::BridgeColorStops& bridge_stops,
                                     uint8_t extend_mode) {
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    if (auto path = fScalerContext.generatePathForGlyphId(
                glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics)) {
        SkPaint paint;
        SkMatrix paintTransform = SkMatrixFromFontationsTransform(transform);
        configure_radial_paint(fill_radial_params, bridge_stops, extend_mode, paint, &paintTransform);
        fCanvas.drawPath(*path, paint);
    }
}

void ColorPainter::configure_sweep_paint(const fontations_ffi::FillSweepParams& sweep_params,
                                         fontations_ffi::BridgeColorStops& bridge_stops,
                                         uint8_t extend_mode,
                                         SkPaint& paint,
                                         SkMatrix* paintTransform) {
    paint.setAntiAlias(fAntialias);
    SkPoint center = SkPoint::Make(sweep_params.x0, -sweep_params.y0);
    std::vector<SkScalar> stops;
    std::vector<SkColor4f> colors;
    populateStopsAndColors(stops, colors, fPalette, fForegroundColor, bridge_stops);
    if (stops.size() == 1) {
        paint.setColor(colors[0]);
        fCanvas.drawPaint(paint);
        return;
    }

    SkTileMode tileMode = ToSkTileMode(extend_mode);
    paint.setColor(SK_ColorBLACK);
    paint.setShader(SkShaders::SweepGradient(
            center, sweep_params.start_angle, sweep_params.end_angle,
            {{colors, stops, tileMode},
             SkGradient::Interpolation{SkGradient::Interpolation::InPremul::kNo,
                                       SkGradient::Interpolation::ColorSpace::kSRGB,
                                       SkGradient::Interpolation::HueMethod::kShorter}},
            paintTransform));
}

void ColorPainter::fill_sweep(const fontations_ffi::FillSweepParams& sweep_params,
                              fontations_ffi::BridgeColorStops& bridge_stops,
                              uint8_t extend_mode) {
    SkPaint paint;
    configure_sweep_paint(sweep_params, bridge_stops, extend_mode, paint);
    fCanvas.drawPaint(paint);
}

void ColorPainter::fill_glyph_sweep(uint16_t glyph_id,
                                    const fontations_ffi::Transform& transform,
                                    const fontations_ffi::FillSweepParams& sweep_params,
                                    fontations_ffi::BridgeColorStops& bridge_stops,
                                    uint8_t extend_mode) {
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    if (auto path = fScalerContext.generatePathForGlyphId(
                glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics)) {
        SkPaint paint;
        SkMatrix paintTransform = SkMatrixFromFontationsTransform(transform);
        configure_sweep_paint(sweep_params, bridge_stops, extend_mode, paint, &paintTransform);
        fCanvas.drawPath(*path, paint);
    }
}

void ColorPainter::push_layer(uint8_t compositeMode) {
    SkPaint paint;
    paint.setBlendMode(ToSkBlendMode(compositeMode));
    fCanvas.saveLayer(nullptr, &paint);
}

void ColorPainter::pop_layer() { fCanvas.restore(); }

BoundsPainter::BoundsPainter(SkFontationsScalerContext& scaler_context,
                             SkMatrix initialTransfom,
                             uint16_t upem)
        : fScalerContext(scaler_context)
        , fMatrixStack({initialTransfom})
        , fUpem(upem)
        , fBounds(SkRect::MakeEmpty()) {}

SkRect BoundsPainter::getBoundingBox() { return fBounds; }

void BoundsPainter::push_transform(const fontations_ffi::Transform& transform_arg) {
    SkMatrix newTop(fMatrixStack.back());
    newTop.preConcat(SkMatrixFromFontationsTransform(transform_arg));
    fMatrixStack.push_back(newTop);
}

void BoundsPainter::pop_transform() { fMatrixStack.pop_back(); }

void BoundsPainter::push_clip_glyph(uint16_t glyph_id) {
    fontations_ffi::BridgeScalerMetrics scalerMetrics;
    if (auto path = fScalerContext.generatePathForGlyphId(
                glyph_id, fUpem, *fontations_ffi::no_hinting_instance(), scalerMetrics)) {
        if (auto newpath = path->tryMakeTransform(fMatrixStack.back())) {
            fBounds.join(newpath->getBounds());
        }
    }
}

void BoundsPainter::push_clip_rectangle(float x_min, float y_min, float x_max, float y_max) {
    const SkRect clipRect = SkRect::MakeLTRB(x_min, -y_min, x_max, -y_max);
    fBounds.join(fMatrixStack.back().mapRect(clipRect));
}

void BoundsPainter::fill_glyph_solid(uint16_t glyph_id, uint16_t, float) {
    push_clip_glyph(glyph_id);
    pop_clip();
}
void BoundsPainter::fill_glyph_radial(uint16_t glyph_id,
                                      const fontations_ffi::Transform&,
                                      const fontations_ffi::FillRadialParams&,
                                      fontations_ffi::BridgeColorStops&,
                                      uint8_t) {
    push_clip_glyph(glyph_id);
    pop_clip();
}
void BoundsPainter::fill_glyph_linear(uint16_t glyph_id,
                                      const fontations_ffi::Transform&,
                                      const fontations_ffi::FillLinearParams&,
                                      fontations_ffi::BridgeColorStops&,
                                      uint8_t) {
    push_clip_glyph(glyph_id);
    pop_clip();
}
void BoundsPainter::fill_glyph_sweep(uint16_t glyph_id,
                                     const fontations_ffi::Transform&,
                                     const fontations_ffi::FillSweepParams&,
                                     fontations_ffi::BridgeColorStops&,
                                     uint8_t) {
    push_clip_glyph(glyph_id);
    pop_clip();
}

}  // namespace sk_fontations

// ============================================================================
// 3. SkFontScanner_Fontations
// ============================================================================

SkFontScanner_Fontations::SkFontScanner_Fontations() {}
SkFontScanner_Fontations::~SkFontScanner_Fontations() {}

bool SkFontScanner_Fontations::scanFile(SkStreamAsset* stream, int* numFaces) const {
    sk_sp<const SkData> fontData = make_data_avoiding_copy(stream);
    stream->rewind();
    rust::Slice<const uint8_t> slice{fontData->bytes(), fontData->size()};
    ::std::uint32_t num_fonts = 0;
    if (!fontations_ffi::font_or_collection(slice, num_fonts)) {
        return false;
    }
    if (numFaces) {
        *numFaces = skia_rs_opt_fontations_scanner_num_faces(num_fonts);
    }
    return true;
}

bool SkFontScanner_Fontations::scanFace(SkStreamAsset* stream,
                                        int faceIndex,
                                        int* numInstances) const {
    sk_sp<const SkData> fontData = make_data_avoiding_copy(stream);
    rust::Box<fontations_ffi::BridgeFontRef> fontRef =
            make_bridge_font_ref(fontData.get(), faceIndex);
    stream->rewind();
    if (!fontations_ffi::font_ref_is_valid(*fontRef)) {
        return false;
    }
    if (numInstances) {
        *numInstances = fontations_ffi::num_named_instances(*fontRef);
    }
    return true;
}

bool SkFontScanner_Fontations::scanInstance(SkStreamAsset* stream,
                                            int faceIndex,
                                            int instanceIndex,
                                            SkString* name,
                                            SkFontStyle* style,
                                            bool* isFixedPitch,
                                            AxisDefinitions* axes,
                                            VariationPosition* position) const {
    sk_sp<const SkData> fontData = make_data_avoiding_copy(stream);
    uint32_t shiftedIdx = skia_rs_opt_fontations_scanner_shifted_index(faceIndex, instanceIndex);
    rust::Box<fontations_ffi::BridgeFontRef> bridgeFontRef =
            make_bridge_font_ref(fontData.get(), shiftedIdx);
    stream->rewind();
    if (!fontations_ffi::font_ref_is_valid(*bridgeFontRef)) {
        return false;
    }

    if (name != nullptr) {
        rust::String readFamilyName = fontations_ffi::family_name(*bridgeFontRef);
        *name = SkString(readFamilyName.data(), readFamilyName.size());
    }
    if (isFixedPitch != nullptr) {
        *isFixedPitch = false;
    }

    using VariationPosition = SkFontArguments::VariationPosition;
    auto getInstancePosition = [&,
        cached = false,
        cachedResult = std::optional<const VariationPosition>(),
        extractedCoords = std::unique_ptr<VariationPosition::Coordinate[]>()
    ]() mutable -> const std::optional<const VariationPosition>& {
        if (cached) {
            return cachedResult;
        }
        cached = true;
        uint32_t instanceShifted = skia_rs_opt_fontations_scanner_shifted_index(0, instanceIndex);
        size_t numNamedInstanceCoords =
                fontations_ffi::coordinates_for_shifted_named_instance_index(
                        *bridgeFontRef,
                        instanceShifted,
                        rust::cxxbridge1::Slice<fontations_ffi::SkiaDesignCoordinate>());
        extractedCoords.reset(new VariationPosition::Coordinate[numNamedInstanceCoords]);

        rust::cxxbridge1::Slice<fontations_ffi::SkiaDesignCoordinate> targetSlice(
                reinterpret_cast<fontations_ffi::SkiaDesignCoordinate*>(extractedCoords.get()),
                numNamedInstanceCoords);
        size_t retrieved = fontations_ffi::coordinates_for_shifted_named_instance_index(
                *bridgeFontRef, instanceShifted, targetSlice);
        if (numNamedInstanceCoords != retrieved) {
            return cachedResult;
        }
        VariationPosition variationPosition;
        variationPosition.coordinateCount = numNamedInstanceCoords;
        variationPosition.coordinates = extractedCoords.get();
        cachedResult.emplace(variationPosition);
        return cachedResult;
    };

    if (style != nullptr) {
        *style = SkFontStyle::Normal();
        auto num = SkToInt(fontations_ffi::num_named_instances(*bridgeFontRef));
        if (instanceIndex > num) {
            return false;
        } else if (instanceIndex == 0) {
            rust::Slice<const fontations_ffi::SkiaDesignCoordinate> coordinates;
            rust::Box<fontations_ffi::BridgeNormalizedCoords> normalizedCoords =
                    resolve_into_normalized_coords(*bridgeFontRef, coordinates);
            fontations_ffi::BridgeFontStyle fontStyle;
            if (fontations_ffi::get_font_style(*bridgeFontRef, *normalizedCoords, fontStyle)) {
                *style = SkFontStyle(fontStyle.weight,
                                     fontStyle.width,
                                     static_cast<SkFontStyle::Slant>(fontStyle.slant));
            }
        } else {
            const std::optional<const VariationPosition>& variationPosition = getInstancePosition();
            if (variationPosition) {
                rust::Box<fontations_ffi::BridgeNormalizedCoords> normalizedCoords =
                        make_normalized_coords(*bridgeFontRef, *variationPosition);
                fontations_ffi::BridgeFontStyle fontStyle;
                if (fontations_ffi::get_font_style(*bridgeFontRef, *normalizedCoords, fontStyle)) {
                    *style = SkFontStyle(fontStyle.weight,
                                         fontStyle.width,
                                         static_cast<SkFontStyle::Slant>(fontStyle.slant));
                }
            }
        }
    }

    if (axes != nullptr) {
        auto size = SkToInt(fontations_ffi::num_axes(*bridgeFontRef));
        axes->reset(size);
        auto variationAxes = std::make_unique<SkFontParameters::Variation::Axis[]>(size);
        sk_fontations::AxisWrapper axisWrapper(variationAxes.get(), size);
        [[maybe_unused]] const auto populated =
                fontations_ffi::populate_axes(*bridgeFontRef, axisWrapper);
        SkASSERT(SkToInt(populated) == size);
        for (auto i = 0; i < size; ++i) {
            const auto var = variationAxes[i];
            (*axes)[i].tag = var.tag;
            (*axes)[i].min = var.min;
            (*axes)[i].def = var.def;
            (*axes)[i].max = var.max;
        }
    }

    if (position != nullptr) {
        const std::optional<const VariationPosition>& variationPosition = getInstancePosition();
        if (variationPosition) {
            position->reset(variationPosition->coordinateCount);
            for (int i = 0; i < variationPosition->coordinateCount; ++i) {
                (*position)[i] = variationPosition->coordinates[i];
            }
        } else {
            position->reset(0);
        }
    }

    return true;
}

sk_sp<SkTypeface> SkFontScanner_Fontations::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                           const SkFontArguments& args) const {
    return SkTypeface_Fontations::MakeFromStream(std::move(stream), args);
}

SkTypeface::FactoryId SkFontScanner_Fontations::getFactoryId() const {
    return SkTypeface_Fontations::FactoryId;
}

std::unique_ptr<SkFontScanner> SkFontScanner_Make_Fontations() {
    return std::make_unique<SkFontScanner_Fontations>();
}

// ============================================================================
// 4. SkFontMgr_Fontations_Empty
// ============================================================================

namespace {

class SkFontMgr_Fontations_Empty : public SkFontMgr {
public:
    SkFontMgr_Fontations_Empty() = default;

protected:
    int onCountFamilies() const override { return 0; }
    void onGetFamilyName(int /*index*/, SkString* /*familyName*/) const override {}
    sk_sp<SkFontStyleSet> onCreateStyleSet(int /*index*/) const override {
        return SkFontStyleSet::CreateEmpty();
    }
    sk_sp<SkFontStyleSet> onMatchFamily(const char /*familyName*/[]) const override {
        return SkFontStyleSet::CreateEmpty();
    }
    sk_sp<SkTypeface> onMatchFamilyStyle(const char /*familyName*/[],
                                         const SkFontStyle& /*fontStyle*/) const override {
        return nullptr;
    }
    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char /*familyName*/[],
                                                  const SkFontStyle&,
                                                  const char* /*bcp47*/[],
                                                  int /*bcp47Count*/,
                                                  SkUnichar /*character*/) const override {
        return nullptr;
    }
    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
    }
    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }
    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return SkTypeface_Fontations::MakeFromStream(std::move(stream), args);
    }
    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(path);
        return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
    }
    sk_sp<SkTypeface> onLegacyMakeTypeface(const char /*familyName*/[],
                                           SkFontStyle /*style*/) const override {
        return nullptr;
    }
};

}  // namespace

sk_sp<SkFontMgr> SkFontMgr_New_Fontations_Empty() {
    return sk_make_sp<SkFontMgr_Fontations_Empty>();
}
