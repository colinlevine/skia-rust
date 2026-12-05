//! SVG DOM element tag lookup, legacy attribute dispatch table, and OpenType-SVG
//! Data URI / identifier formatting helpers.

use crate::types::Tag;

/// Looks up an SVG element tag name (excluding `"svg"`, which requires root/inner context,
/// though `"svg"` also maps to `Tag::Svg`), matching `gTagFactories` in `SkSVGDOM.cpp`.
pub fn lookup_tag(name: &str) -> Option<Tag> {
    if name == "svg" {
        return Some(Tag::Svg);
    }
    const TAGS: [(&str, Tag); 44] = [
        ("a", Tag::G),
        ("circle", Tag::Circle),
        ("clipPath", Tag::ClipPath),
        ("defs", Tag::Defs),
        ("ellipse", Tag::Ellipse),
        ("feBlend", Tag::FeBlend),
        ("feColorMatrix", Tag::FeColorMatrix),
        ("feComponentTransfer", Tag::FeComponentTransfer),
        ("feComposite", Tag::FeComposite),
        ("feDiffuseLighting", Tag::FeDiffuseLighting),
        ("feDisplacementMap", Tag::FeDisplacementMap),
        ("feDistantLight", Tag::FeDistantLight),
        ("feFlood", Tag::FeFlood),
        ("feFuncA", Tag::FeFuncA),
        ("feFuncB", Tag::FeFuncB),
        ("feFuncG", Tag::FeFuncG),
        ("feFuncR", Tag::FeFuncR),
        ("feGaussianBlur", Tag::FeGaussianBlur),
        ("feImage", Tag::FeImage),
        ("feMerge", Tag::FeMerge),
        ("feMergeNode", Tag::FeMergeNode),
        ("feMorphology", Tag::FeMorphology),
        ("feOffset", Tag::FeOffset),
        ("fePointLight", Tag::FePointLight),
        ("feSpecularLighting", Tag::FeSpecularLighting),
        ("feSpotLight", Tag::FeSpotLight),
        ("feTurbulence", Tag::FeTurbulence),
        ("filter", Tag::Filter),
        ("g", Tag::G),
        ("image", Tag::Image),
        ("line", Tag::Line),
        ("linearGradient", Tag::LinearGradient),
        ("mask", Tag::Mask),
        ("path", Tag::Path),
        ("pattern", Tag::Pattern),
        ("polygon", Tag::Polygon),
        ("polyline", Tag::Polyline),
        ("radialGradient", Tag::RadialGradient),
        ("rect", Tag::Rect),
        ("stop", Tag::Stop),
        ("text", Tag::Text),
        ("textPath", Tag::TextPath),
        ("tspan", Tag::TSpan),
        ("use", Tag::Use),
    ];
    TAGS.binary_search_by_key(&name, |e| e.0)
        .ok()
        .map(|i| TAGS[i].1)
}

/// Legacy `SkSVGAttribute` dispatch kind matching `gAttributeParseInfo` in `SkSVGDOM.cpp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LegacyAttrKind {
    Length = 0,
    ObbUnits = 1,
    PreserveAspectRatio = 2,
    Style = 3,
    String = 4,
    Transform = 5,
    ViewBox = 6,
    Iri = 7,
}

/// Legacy attribute IDs matching `SkSVGAttribute` enum values used by `gAttributeParseInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LegacyAttrId {
    Cx = 0,
    Cy = 1,
    FilterUnits = 2,
    Fx = 3,
    Fy = 4,
    Height = 5,
    PreserveAspectRatio = 6,
    R = 7,
    Rx = 8,
    Ry = 9,
    Unknown = 10,
    Text = 11,
    Transform = 12,
    ViewBox = 13,
    Width = 14,
    X = 15,
    X1 = 16,
    X2 = 17,
    Href = 18,
    Y = 19,
    Y1 = 20,
    Y2 = 21,
}

/// Looks up a legacy attribute in the sorted 22-entry table matching `gAttributeParseInfo`
/// in `SkSVGDOM.cpp`.
pub fn lookup_legacy_attr(name: &str) -> Option<(LegacyAttrId, LegacyAttrKind)> {
    const TABLE: [(&str, LegacyAttrId, LegacyAttrKind); 22] = [
        ("cx", LegacyAttrId::Cx, LegacyAttrKind::Length),
        ("cy", LegacyAttrId::Cy, LegacyAttrKind::Length),
        ("filterUnits", LegacyAttrId::FilterUnits, LegacyAttrKind::ObbUnits),
        ("fx", LegacyAttrId::Fx, LegacyAttrKind::Length),
        ("fy", LegacyAttrId::Fy, LegacyAttrKind::Length),
        ("height", LegacyAttrId::Height, LegacyAttrKind::Length),
        (
            "preserveAspectRatio",
            LegacyAttrId::PreserveAspectRatio,
            LegacyAttrKind::PreserveAspectRatio,
        ),
        ("r", LegacyAttrId::R, LegacyAttrKind::Length),
        ("rx", LegacyAttrId::Rx, LegacyAttrKind::Length),
        ("ry", LegacyAttrId::Ry, LegacyAttrKind::Length),
        ("style", LegacyAttrId::Unknown, LegacyAttrKind::Style),
        ("text", LegacyAttrId::Text, LegacyAttrKind::String),
        ("transform", LegacyAttrId::Transform, LegacyAttrKind::Transform),
        ("viewBox", LegacyAttrId::ViewBox, LegacyAttrKind::ViewBox),
        ("width", LegacyAttrId::Width, LegacyAttrKind::Length),
        ("x", LegacyAttrId::X, LegacyAttrKind::Length),
        ("x1", LegacyAttrId::X1, LegacyAttrKind::Length),
        ("x2", LegacyAttrId::X2, LegacyAttrKind::Length),
        ("xlink:href", LegacyAttrId::Href, LegacyAttrKind::Iri),
        ("y", LegacyAttrId::Y, LegacyAttrKind::Length),
        ("y1", LegacyAttrId::Y1, LegacyAttrKind::Length),
        ("y2", LegacyAttrId::Y2, LegacyAttrKind::Length),
    ];
    TABLE
        .binary_search_by_key(&name, |e| e.0)
        .ok()
        .map(|i| (TABLE[i].1, TABLE[i].2))
}

/// Finds the Base64 payload slice inside a `data:<prefix>...;base64,<payload>` URI,
/// matching `DataResourceProvider::decode_datauri` in `SkSVGOpenTypeSVGDecoder.cpp`.
pub fn extract_data_uri_base64<'a>(prefix: &[u8], uri: &'a [u8]) -> Option<&'a [u8]> {
    const MARKER: &[u8] = b";base64,";
    if !uri.starts_with(prefix) {
        return None;
    }
    let after = &uri[prefix.len()..];
    let pos = after.windows(MARKER.len()).position(|w| w == MARKER)?;
    Some(&after[pos + MARKER.len()..])
}

/// Formats OpenType-SVG palette variable name (`"color0"`, `"color1"`, ...),
/// matching `SkSVGOpenTypeSVGDecoder::render`.
pub fn format_opentype_color_id(index: u32) -> String {
    format!("color{index}")
}

/// Formats OpenType-SVG glyph node ID (`"glyph0"`, `"glyph42"`, ...),
/// matching `SkSVGOpenTypeSVGDecoder::render`.
pub fn format_opentype_glyph_id(glyph_id: u32) -> String {
    format!("glyph{glyph_id}")
}
