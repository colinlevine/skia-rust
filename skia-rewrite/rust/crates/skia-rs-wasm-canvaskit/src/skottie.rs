//! Skottie property, slot, transform, asset lookup, logger routing, and
//! editor key mapping logic for CanvasKit (`skottie_bindings.cpp`).

use crate::color_matrix::Color4f;

/// Paragraph `TextAlign` raw values (`kLeft=0, kRight=1, kCenter=2, kJustify=3, kStart=4, kEnd=5`).
pub const PARA_TEXT_ALIGN_LEFT: i32 = 0;
pub const PARA_TEXT_ALIGN_RIGHT: i32 = 1;
pub const PARA_TEXT_ALIGN_CENTER: i32 = 2;

/// `SkTextUtils::Align` raw values (`kLeft_Align=0, kCenter_Align=1, kRight_Align=2`).
pub const SK_TEXT_UTILS_ALIGN_LEFT: i32 = 0;
pub const SK_TEXT_UTILS_ALIGN_CENTER: i32 = 1;
pub const SK_TEXT_UTILS_ALIGN_RIGHT: i32 = 2;

/// `SkUnicode::LineBreakType` raw values (`kSoftLineBreak=0, kHardLineBreak=100`).
pub const LINE_BREAK_SOFT: i32 = 0;
pub const LINE_BREAK_HARD: i32 = 100;

/// `skottie::Shaper::LinebreakPolicy` raw values (`kParagraph=0, kExplicit=1`).
pub const SHAPER_LINEBREAK_PARAGRAPH: i32 = 0;
pub const SHAPER_LINEBREAK_EXPLICIT: i32 = 1;

/// `para::TextDirection` raw values (`kRtl=0, kLtr=1`).
pub const PARA_DIR_RTL: i32 = 0;
pub const PARA_DIR_LTR: i32 = 1;

/// `skottie::Shaper::Direction` raw values (`kLTR=0, kRTL=1`).
pub const SHAPER_DIR_LTR: i32 = 0;
pub const SHAPER_DIR_RTL: i32 = 1;

/// Converts `para::TextAlign` -> `SkTextUtils::Align`, matching `SimpleSlottableTextProperty`.
pub const fn para_align_to_skottie_halign(para_align: i32) -> i32 {
    match para_align {
        PARA_TEXT_ALIGN_LEFT => SK_TEXT_UTILS_ALIGN_LEFT,
        PARA_TEXT_ALIGN_CENTER => SK_TEXT_UTILS_ALIGN_CENTER,
        PARA_TEXT_ALIGN_RIGHT => SK_TEXT_UTILS_ALIGN_RIGHT,
        _ => SK_TEXT_UTILS_ALIGN_LEFT,
    }
}

/// Converts `SkTextUtils::Align` -> `para::TextAlign`, matching `ManagedAnimation::getTextSlot`.
pub const fn skottie_halign_to_para_align(skottie_align: i32) -> i32 {
    match skottie_align {
        SK_TEXT_UTILS_ALIGN_LEFT => PARA_TEXT_ALIGN_LEFT,
        SK_TEXT_UTILS_ALIGN_RIGHT => PARA_TEXT_ALIGN_RIGHT,
        SK_TEXT_UTILS_ALIGN_CENTER => PARA_TEXT_ALIGN_CENTER,
        _ => PARA_TEXT_ALIGN_LEFT,
    }
}

/// Converts `SkUnicode::LineBreakType` -> `skottie::Shaper::LinebreakPolicy`.
pub const fn line_break_to_shaper_policy(line_break: i32) -> i32 {
    if line_break == LINE_BREAK_SOFT {
        SHAPER_LINEBREAK_PARAGRAPH
    } else {
        SHAPER_LINEBREAK_EXPLICIT
    }
}

/// Converts `skottie::Shaper::LinebreakPolicy` -> `SkUnicode::LineBreakType`.
pub const fn shaper_policy_to_line_break(policy: i32) -> i32 {
    if policy == SHAPER_LINEBREAK_PARAGRAPH {
        LINE_BREAK_SOFT
    } else {
        LINE_BREAK_HARD
    }
}

/// Converts `para::TextDirection` -> `skottie::Shaper::Direction`.
pub const fn para_dir_to_shaper_dir(para_dir: i32) -> i32 {
    if para_dir == PARA_DIR_RTL {
        SHAPER_DIR_RTL
    } else {
        SHAPER_DIR_LTR
    }
}

/// Converts `skottie::Shaper::Direction` -> `para::TextDirection`.
pub const fn shaper_dir_to_para_dir(shaper_dir: i32) -> i32 {
    if shaper_dir == SHAPER_DIR_LTR {
        PARA_DIR_LTR
    } else {
        PARA_DIR_RTL
    }
}

/// Packs a Skottie color slot into 4 floats (`Color4f` or `[-1, -1, -1, -1]` sentinel when absent),
/// matching `ManagedAnimation::getColorSlot`.
pub fn pack_color_slot(color: Option<u32>) -> [f32; 4] {
    match color {
        Some(c) => Color4f::from_sk_color(c).to_array(),
        None => [-1.0, -1.0, -1.0, -1.0],
    }
}

/// Packs a Skottie vec2 slot into `[x, y, 1.0]` when present or `[0.0, 0.0, -1.0]` sentinel
/// when absent, matching `ManagedAnimation::getVec2Slot`.
pub const fn pack_vec2_slot(vec2: Option<[f32; 2]>) -> [f32; 3] {
    match vec2 {
        Some([x, y]) => [x, y, 1.0],
        None => [0.0, 0.0, -1.0],
    }
}

/// Unpacked 9-scalar Skottie transform property value:
/// `[anchor_x, anchor_y, pos_x, pos_y, scale_x, scale_y, rotation, skew, skew_axis]`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SkottieTransform {
    pub anchor: [f32; 2],
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub skew: f32,
    pub skew_axis: f32,
}

impl SkottieTransform {
    pub const fn from_array(v: [f32; 9]) -> Self {
        Self {
            anchor: [v[0], v[1]],
            position: [v[2], v[3]],
            scale: [v[4], v[5]],
            rotation: v[6],
            skew: v[7],
            skew_axis: v[8],
        }
    }

    pub const fn to_array(self) -> [f32; 9] {
        [
            self.anchor[0],
            self.anchor[1],
            self.position[0],
            self.position[1],
            self.scale[0],
            self.scale[1],
            self.rotation,
            self.skew,
            self.skew_axis,
        ]
    }
}

/// Maps a DOM `KeyboardEvent.key` string to the `SkUnichar` expected by `skottie_utils::TextEditor`,
/// matching `ManagedAnimation::dispatchEditorKey` in `skottie_bindings.cpp`:
/// - `"ArrowLeft"` -> `'['`
/// - `"ArrowRight"` -> `']'`
/// - `"Backspace"` -> `'\\'`
/// - Any single valid UTF-8 Unicode scalar value -> that code point
/// - Anything else (empty, multi-codepoint key name like `"Shift"`, invalid UTF-8) -> `-1`
pub fn map_editor_key_to_unichar(key: &str) -> i32 {
    match key {
        "ArrowLeft" => '[' as i32,
        "ArrowRight" => ']' as i32,
        "Backspace" => '\\' as i32,
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => ch as i32,
                _ => -1,
            }
        }
    }
}

/// Routes a `skottie::Logger::Level` (`is_error`) to the JS callback method name.
pub const fn logger_method_name(is_error: bool) -> &'static str {
    if is_error {
        "onError"
    } else {
        "onWarning"
    }
}

/// Asset name index table matching `SkottieAssetProvider::findAsset` (exact name match,
/// ignoring path and id).
#[derive(Debug, Default)]
pub struct SkottieAssetIndex {
    names: Vec<String>,
}

impl SkottieAssetIndex {
    pub fn new() -> Self {
        Self { names: Vec::new() }
    }

    pub fn push(&mut self, name: String) -> usize {
        let idx = self.names.len();
        self.names.push(name);
        idx
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_property_enum_roundtrips() {
        assert_eq!(
            skottie_halign_to_para_align(para_align_to_skottie_halign(PARA_TEXT_ALIGN_CENTER)),
            PARA_TEXT_ALIGN_CENTER
        );
        assert_eq!(
            skottie_halign_to_para_align(para_align_to_skottie_halign(PARA_TEXT_ALIGN_RIGHT)),
            PARA_TEXT_ALIGN_RIGHT
        );
        // Justify/Start/End fall back to Left
        assert_eq!(para_align_to_skottie_halign(3), SK_TEXT_UTILS_ALIGN_LEFT);

        assert_eq!(
            shaper_policy_to_line_break(line_break_to_shaper_policy(LINE_BREAK_SOFT)),
            LINE_BREAK_SOFT
        );
        assert_eq!(
            shaper_policy_to_line_break(line_break_to_shaper_policy(LINE_BREAK_HARD)),
            LINE_BREAK_HARD
        );

        assert_eq!(
            shaper_dir_to_para_dir(para_dir_to_shaper_dir(PARA_DIR_RTL)),
            PARA_DIR_RTL
        );
        assert_eq!(
            shaper_dir_to_para_dir(para_dir_to_shaper_dir(PARA_DIR_LTR)),
            PARA_DIR_LTR
        );
    }

    #[test]
    fn slot_packing_and_sentinels() {
        assert_eq!(pack_color_slot(None), [-1.0, -1.0, -1.0, -1.0]);
        let red = pack_color_slot(Some(0xFFFF0000));
        assert!((red[0] - 1.0).abs() < 1e-6);
        assert!((red[3] - 1.0).abs() < 1e-6);

        assert_eq!(pack_vec2_slot(None), [0.0, 0.0, -1.0]);
        assert_eq!(pack_vec2_slot(Some([12.5, -3.0])), [12.5, -3.0, 1.0]);

        let raw = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 45.0, 0.25, 90.0];
        assert_eq!(SkottieTransform::from_array(raw).to_array(), raw);
    }

    #[test]
    fn editor_key_mapping_and_asset_lookup() {
        assert_eq!(map_editor_key_to_unichar("ArrowLeft"), '[' as i32);
        assert_eq!(map_editor_key_to_unichar("ArrowRight"), ']' as i32);
        assert_eq!(map_editor_key_to_unichar("Backspace"), '\\' as i32);
        assert_eq!(map_editor_key_to_unichar("a"), 'a' as i32);
        assert_eq!(map_editor_key_to_unichar("é"), 'é' as i32);
        assert_eq!(map_editor_key_to_unichar("Shift"), -1);
        assert_eq!(map_editor_key_to_unichar(""), -1);

        assert_eq!(logger_method_name(true), "onError");
        assert_eq!(logger_method_name(false), "onWarning");

        let mut idx = SkottieAssetIndex::new();
        idx.push("img_0.png".to_string());
        idx.push("font.ttf".to_string());
        assert_eq!(idx.find("font.ttf"), Some(1));
        assert_eq!(idx.find("missing"), None);
    }
}
