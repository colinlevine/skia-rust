//! SVG filter graph, context, subregion resolution, colorspace conversion,
//! and input resolution logic ported from `SkSVGFilter.cpp`,
//! `SkSVGFilterContext.cpp`, and `SkSVGFe.cpp`.

use std::collections::HashMap;

use crate::types::{
    ColorMatrix, Colorspace, ColorspaceConversion, FeInputTypeKind, InputAction, Length,
    ObjectBoundingBoxUnits, PaintShaderBase, Rect, SubregionLookup,
};

/// Returns the default boundary lengths for an `SkSVGFe` node when x/y/width/height
/// attributes are omitted: `(0%, 0%, 100%, 100%)`.
#[inline]
pub fn resolve_fe_boundary_lengths(
    x: Option<Length>,
    y: Option<Length>,
    width: Option<Length>,
    height: Option<Length>,
) -> (Length, Length, Length, Length) {
    (
        x.unwrap_or_else(|| Length::percentage(0.0)),
        y.unwrap_or_else(|| Length::percentage(0.0)),
        width.unwrap_or_else(|| Length::percentage(100.0)),
        height.unwrap_or_else(|| Length::percentage(100.0)),
    )
}

/// Returns `true` if any input in `inputs` is a standard input (or `Unspecified`
/// when the previous filter result is `SourceGraphic`).
/// Matches `AnyIsStandardInput` in `SkSVGFe.cpp`.
pub fn any_is_standard_input(
    inputs: &[FeInputTypeKind],
    previous_result_is_source_graphic: bool,
) -> bool {
    for &kind in inputs {
        match kind {
            FeInputTypeKind::FilterPrimitiveReference => {}
            FeInputTypeKind::SourceGraphic
            | FeInputTypeKind::SourceAlpha
            | FeInputTypeKind::BackgroundImage
            | FeInputTypeKind::BackgroundAlpha
            | FeInputTypeKind::FillPaint
            | FeInputTypeKind::StrokePaint => return true,
            FeInputTypeKind::Unspecified => {
                if previous_result_is_source_graphic {
                    return true;
                }
            }
        }
    }
    false
}

/// Computes the resolved filter primitive subregion per SVG 1.1
/// §15.7.3 Filter primitive subregion, matching `SkSVGFe::resolveFilterSubregion`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_filter_subregion(
    filter_effects_region: Rect,
    input_kinds: &[FeInputTypeKind],
    input_subregions: &[Rect],
    previous_result_is_source_graphic: bool,
    boundaries: Rect,
    has_x: bool,
    has_y: bool,
    has_width: bool,
    has_height: bool,
) -> Rect {
    let default_subregion = if input_kinds.is_empty()
        || any_is_standard_input(input_kinds, previous_result_is_source_graphic)
    {
        filter_effects_region
    } else {
        let mut r = input_subregions
            .first()
            .copied()
            .unwrap_or(filter_effects_region);
        for &sub in input_subregions.iter().skip(1) {
            r.join(sub);
        }
        r
    };

    let x = if has_x {
        boundaries.left
    } else {
        default_subregion.left
    };
    let y = if has_y {
        boundaries.top
    } else {
        default_subregion.top
    };
    let w = if has_width {
        boundaries.width()
    } else {
        default_subregion.width()
    };
    let h = if has_height {
        boundaries.height()
    } else {
        default_subregion.height()
    };

    Rect::from_xywh(x, y, w, h)
}

/// Resolves the active colorspace for a filter effect node (`Auto` -> `SRgb`).
/// Matches `SkSVGFe::resolveColorspace`.
#[inline]
pub const fn resolve_fe_colorspace(inherited: Colorspace) -> Colorspace {
    match inherited {
        Colorspace::Auto => Colorspace::SRgb,
        other => other,
    }
}

/// Returns whether the final filter DAG output needs a Linear->sRGB conversion.
/// Matches `SkSVGFilter::buildFilterDAG`.
#[inline]
pub const fn filter_needs_final_linear_to_srgb(final_cs: Colorspace) -> bool {
    !matches!(final_cs, Colorspace::SRgb)
}

/// Determines the colorspace conversion needed between `src` and `dst`.
/// Matches `ConvertFilterColorspace` in `SkSVGFilterContext.cpp`.
#[inline]
pub const fn colorspace_conversion(src: Colorspace, dst: Colorspace) -> ColorspaceConversion {
    match (src, dst) {
        (Colorspace::Auto, Colorspace::Auto)
        | (Colorspace::SRgb, Colorspace::SRgb)
        | (Colorspace::LinearRgb, Colorspace::LinearRgb) => ColorspaceConversion::None,
        (Colorspace::SRgb, Colorspace::LinearRgb) => ColorspaceConversion::SRgbToLinear,
        _ => ColorspaceConversion::LinearToSRgb,
    }
}

/// Determines how `SkSVGFilterContext::filterPrimitiveSubregion` resolves a subregion.
#[inline]
pub const fn subregion_lookup_kind(input_kind: FeInputTypeKind) -> SubregionLookup {
    match input_kind {
        FeInputTypeKind::FilterPrimitiveReference => SubregionLookup::ById,
        FeInputTypeKind::Unspecified => SubregionLookup::PreviousResult,
        _ => SubregionLookup::FilterEffectsRegion,
    }
}

/// Determines how `SkSVGFilterContext::getInput` resolves an input type.
#[inline]
pub const fn resolve_input_action(input_kind: FeInputTypeKind) -> InputAction {
    match input_kind {
        FeInputTypeKind::SourceAlpha => InputAction::SourceAlpha,
        FeInputTypeKind::SourceGraphic => InputAction::SourceGraphic,
        FeInputTypeKind::FillPaint => InputAction::FillPaint,
        FeInputTypeKind::StrokePaint => InputAction::StrokePaint,
        FeInputTypeKind::FilterPrimitiveReference => InputAction::ReferenceById,
        FeInputTypeKind::Unspecified => InputAction::PreviousResult,
        FeInputTypeKind::BackgroundImage | FeInputTypeKind::BackgroundAlpha => {
            InputAction::Unhandled
        }
    }
}

/// Returns the 4x5 color matrix for `SourceAlpha`: zeroes RGB, preserves A (`scale(0,0,0,1)`).
/// Matches `SkSVGFilterContext::getInput` `kSourceAlpha`.
#[inline]
pub const fn source_alpha_color_matrix() -> ColorMatrix {
    [
        0.0, 0.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, 0.0, 1.0, 0.0,
    ]
}

/// Determines how `paint_as_shader` constructs the base shader from an `SkPaint`.
/// Matches `paint_as_shader` in `SkSVGFilterContext.cpp`.
#[inline]
pub fn paint_shader_base(has_shader: bool, alpha: f32) -> PaintShaderBase {
    if has_shader && alpha < 1.0 {
        PaintShaderBase::UseExistingShaderWithAlphaBlend
    } else if !has_shader {
        PaintShaderBase::UseSolidColorShader
    } else {
        PaintShaderBase::UseExistingShader
    }
}

/// Named or unnamed filter primitive result tracked by `FilterContext`.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterResult<T> {
    pub filter: Option<T>,
    pub subregion: Rect,
    pub colorspace: Colorspace,
}

/// Safe Rust filter graph state mirroring `SkSVGFilterContext`.
#[derive(Clone, Debug)]
pub struct FilterContext<T> {
    filter_effects_region: Rect,
    primitive_units: ObjectBoundingBoxUnits,
    results: HashMap<String, FilterResult<T>>,
    previous_result: FilterResult<T>,
}

impl<T: Clone> FilterContext<T> {
    pub fn new(filter_effects_region: Rect, primitive_units: ObjectBoundingBoxUnits) -> Self {
        Self {
            filter_effects_region,
            primitive_units,
            results: HashMap::new(),
            previous_result: FilterResult {
                filter: None,
                subregion: filter_effects_region,
                colorspace: Colorspace::SRgb,
            },
        }
    }

    #[inline]
    pub const fn filter_effects_region(&self) -> Rect {
        self.filter_effects_region
    }

    #[inline]
    pub const fn primitive_units(&self) -> ObjectBoundingBoxUnits {
        self.primitive_units
    }

    pub fn find_result_by_id(&self, id: &str) -> Option<&FilterResult<T>> {
        self.results.get(id)
    }

    pub fn filter_primitive_subregion(
        &self,
        input_kind: FeInputTypeKind,
        id: Option<&str>,
    ) -> Rect {
        match subregion_lookup_kind(input_kind) {
            SubregionLookup::ById => id
                .and_then(|k| self.results.get(k))
                .map(|r| r.subregion)
                .unwrap_or(self.filter_effects_region),
            SubregionLookup::PreviousResult => self.previous_result.subregion,
            SubregionLookup::FilterEffectsRegion => self.filter_effects_region,
        }
    }

    pub fn register_result(
        &mut self,
        id: String,
        filter: Option<T>,
        subregion: Rect,
        colorspace: Colorspace,
    ) {
        debug_assert!(!id.is_empty());
        self.results.insert(
            id,
            FilterResult {
                filter,
                subregion,
                colorspace,
            },
        );
    }

    pub fn set_previous_result(
        &mut self,
        filter: Option<T>,
        subregion: Rect,
        colorspace: Colorspace,
    ) {
        self.previous_result = FilterResult {
            filter,
            subregion,
            colorspace,
        };
    }

    #[inline]
    pub fn previous_result_is_source_graphic(&self) -> bool {
        self.previous_result.filter.is_none()
    }

    #[inline]
    pub fn previous_result(&self) -> &FilterResult<T> {
        &self.previous_result
    }
}
