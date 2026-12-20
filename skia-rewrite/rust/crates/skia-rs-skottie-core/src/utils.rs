//! Skottie utility algorithms (`modules/skottie/utils/SkottieUtils.cpp`,
//! `TextEditor.cpp`, `TextPreshape.cpp`, and `src/SkottieTool.cpp`).

use crate::{pin_f32, pin_f64};

// ============================================================================
// CustomPropertyManager helpers (`SkottieUtils.cpp`)
// ============================================================================

/// Builds the property key for `CustomPropertyManager::acceptKey`.
/// Returns `None` if `name` does not start with `prefix`.
pub fn accept_property_key(
    collapse_mode: bool,
    prefix: &str,
    name: &str,
    current_node: &str,
    suffix: &str,
) -> Option<String> {
    if !name.starts_with(prefix) {
        return None;
    }
    if collapse_mode {
        Some(name.to_string())
    } else {
        let mut s = String::with_capacity(current_node.len() + suffix.len());
        s.push_str(current_node);
        s.push_str(suffix);
        Some(s)
    }
}

/// Appends a node name onto `current_node` with `.` separator (`onEnterNode`).
pub fn push_node_path(current_node: &str, node_name: &str) -> String {
    if current_node.is_empty() {
        node_name.to_string()
    } else {
        let mut s = String::with_capacity(current_node.len() + 1 + node_name.len());
        s.push_str(current_node);
        s.push('.');
        s.push_str(node_name);
        s
    }
}

/// Pops a trailing node name from `current_node` (`onLeavingNode`).
pub fn pop_node_path(current_node: &str, node_name: &str) -> String {
    let length = node_name.len();
    if current_node.len() > length {
        current_node[..current_node.len() - length - 1].to_string()
    } else {
        String::new()
    }
}

// ============================================================================
// TextEditor helpers (`TextEditor.cpp`)
// ============================================================================

/// Validates one UTF-8 codepoint starting at `bytes[0]`, returning its byte
/// length (`1..=4`) or `None` if invalid. Mirrors `SkUTF::NextUTF8`.
pub fn utf8_next_len(bytes: &[u8]) -> Option<usize> {
    let b0 = *bytes.first()?;
    if b0 < 0x80 {
        return Some(1);
    }
    if b0 < 0xC2 {
        return None;
    }
    if b0 < 0xE0 {
        if bytes.len() < 2 || (bytes[1] & 0xC0) != 0x80 {
            return None;
        }
        return Some(2);
    }
    if b0 < 0xF0 {
        if bytes.len() < 3 || (bytes[1] & 0xC0) != 0x80 || (bytes[2] & 0xC0) != 0x80 {
            return None;
        }
        let cp = ((b0 as u32 & 0x0F) << 12)
            | ((bytes[1] as u32 & 0x3F) << 6)
            | (bytes[2] as u32 & 0x3F);
        if cp < 0x800 || (0xD800..=0xDFFF).contains(&cp) {
            return None;
        }
        return Some(3);
    }
    if b0 <= 0xF4 {
        if bytes.len() < 4
            || (bytes[1] & 0xC0) != 0x80
            || (bytes[2] & 0xC0) != 0x80
            || (bytes[3] & 0xC0) != 0x80
        {
            return None;
        }
        let cp = ((b0 as u32 & 0x07) << 18)
            | ((bytes[1] as u32 & 0x3F) << 12)
            | ((bytes[2] as u32 & 0x3F) << 6)
            | (bytes[3] as u32 & 0x3F);
        if !(0x10000..=0x10FFFF).contains(&cp) {
            return None;
        }
        return Some(4);
    }
    None
}

/// Advances `index` by one UTF-8 codepoint (`TextEditor.cpp`: `next_utf8`).
pub fn next_utf8_index(bytes: &[u8], index: usize) -> usize {
    if index >= bytes.len() {
        return index;
    }
    match utf8_next_len(&bytes[index..]) {
        Some(len) => index + len,
        None => index,
    }
}

/// Steps `index` backward by one UTF-8 codepoint (`TextEditor.cpp`: `prev_utf8`).
pub fn prev_utf8_index(bytes: &[u8], index: usize) -> usize {
    let max_probe = 4.min(index);
    for i in 1..=max_probe {
        if utf8_next_len(&bytes[index - i..]).is_some() {
            return index - i;
        }
    }
    index
}

/// Normalizes potentially inverted selection endpoints `(a, b)`.
#[inline]
pub fn normalize_selection(a: usize, b: usize) -> (usize, usize) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Finds the index of the glyph whose device-bounds center is closest to `pt`.
pub fn closest_glyph_index(centers: &[[f32; 2]], pt: [f32; 2]) -> usize {
    let mut min_dist = f32::MAX;
    let mut min_idx = 0usize;
    for (i, c) in centers.iter().enumerate() {
        let dx = c[0] - pt[0];
        let dy = c[1] - pt[1];
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < min_dist {
            min_dist = dist;
            min_idx = i;
        }
    }
    min_idx
}

/// Zero-allocation flat-slice version of [`closest_glyph_index`] (`[x0, y0, x1, y1, ...]`).
pub fn closest_glyph_index_flat(centers_xy: &[f32], pt: [f32; 2]) -> usize {
    let (pairs, _) = centers_xy.as_chunks::<2>();
    closest_glyph_index(pairs, pt)
}

/// Computes whether the blinking cursor is currently visible at 2 Hz.
#[inline]
pub fn cursor_blink_visible(elapsed_ms: i64) -> bool {
    const CURSOR_HZ: f64 = 2.0;
    let cycle = ((elapsed_ms as f64) * 0.001 * CURSOR_HZ) as i64;
    (cycle & 1) == 0
}

/// Maps a UTF-8 cursor byte index to the corresponding glyph index.
pub fn cursor_glyph_index(cursor_idx: usize, prev_utf8_idx: usize, clusters: &[usize]) -> usize {
    if cursor_idx == 0 || clusters.is_empty() {
        return 0;
    }
    for (i, &cl) in clusters.iter().enumerate() {
        if cl >= prev_utf8_idx {
            return i;
        }
    }
    clusters.len() - 1
}

/// Computed cursor transform and stroke widths for `TextEditor::drawCursor`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorLayout {
    pub cscale: f32,
    pub cxpos: f32,
    pub cypos: f32,
    pub inner_width: f32,
    pub outer_width: f32,
}

#[inline]
pub fn compute_cursor_layout(
    text_size: f32,
    scale: f32,
    cursor_idx: usize,
    glyph_advance: f32,
    cursor_bounds_w: f32,
    cursor_bounds_h: f32,
    cursor_weight: f32,
) -> CursorLayout {
    let cscale = text_size * scale;
    let cxpos = (if cursor_idx != 0 { glyph_advance } else { 0.0 })
        - cursor_bounds_w * cscale * 0.5;
    let cypos = -cursor_bounds_h * cscale;
    let inner_width = cscale * cursor_weight * 0.05;
    let outer_width = inner_width * 3.0 / 2.0;
    CursorLayout {
        cscale,
        cxpos,
        cypos,
        inner_width,
        outer_width,
    }
}

// ============================================================================
// TextPreshape helpers (`TextPreshape.cpp`)
// ============================================================================

pub const PRESHAPE_MIN_FONT_SIZE: f32 = 0.1_f32;
pub const PRESHAPE_MAX_FONT_SIZE: f32 = 1296.0_f32;
pub const PRESHAPE_NORMALIZED_FONT_SIZE: f32 = 100.0_f32;

/// Appends `"_preshaped"` to a Lottie font name.
pub fn preshaped_font_name(font_name: &str) -> String {
    let mut s = String::with_capacity(font_name.len() + 10);
    s.push_str(font_name);
    s.push_str("_preshaped");
    s
}

#[inline]
pub fn preshape_clamp_font_size(size: f32) -> f32 {
    pin_f32(size, PRESHAPE_MIN_FONT_SIZE, PRESHAPE_MAX_FONT_SIZE)
}

#[inline]
pub fn preshape_glyph_scale(font_size: f32) -> f32 {
    PRESHAPE_NORMALIZED_FONT_SIZE / font_size
}

/// Converts a quadratic Bezier `(p0, p1, p2)` into Lottie relative `(out_tan, in_tan)`
/// matching `SkConvertQuadToCubic`:
///   `c1 = p0 + (2/3)*(p1 - p0)` => `out_tan = c1 - p0 = (2/3)*(p1 - p0)`
///   `c2 = p2 + (2/3)*(p1 - p2)` => `in_tan  = c2 - p2 = (2/3)*(p1 - p2)`
#[inline]
pub fn quad_to_lottie_tangents(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    const TWO_THIRDS: f32 = 2.0_f32 / 3.0_f32;
    let c1 = [
        p0[0] + TWO_THIRDS * (p1[0] - p0[0]),
        p0[1] + TWO_THIRDS * (p1[1] - p0[1]),
    ];
    let c2 = [
        p2[0] + TWO_THIRDS * (p1[0] - p2[0]),
        p2[1] + TWO_THIRDS * (p1[1] - p2[1]),
    ];
    ([c1[0] - p0[0], c1[1] - p0[1]], [c2[0] - p2[0], c2[1] - p2[1]])
}

// ============================================================================
// SkottieTool timeline helper (`SkottieTool.cpp`)
// ============================================================================

pub const SKOTTIE_TOOL_MAX_FRAMES: i32 = 10000;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolRenderPlan {
    pub frame0: f64,
    pub duration: f64,
    pub fps: f64,
    pub fps_scale: f64,
    pub frame_count: i32,
}

/// Computes the frame-range & FPS plan for `SkottieTool`.
pub fn compute_tool_render_plan(
    t0_raw: f64,
    t1_raw: f64,
    anim_duration: f64,
    native_fps: f64,
    requested_fps: f64,
) -> Option<ToolRenderPlan> {
    let t0 = pin_f64(t0_raw, 0.0, 1.0);
    let t1 = pin_f64(t1_raw, t0, 1.0);
    let frame0 = anim_duration * t0 * native_fps;
    let duration = anim_duration * (t1 - t0);

    let mut fps = if requested_fps > 0.0 {
        requested_fps
    } else {
        native_fps
    };
    if fps <= 0.0 {
        return None;
    }

    let mut frame_count = (duration * fps) as i32;
    if frame_count > SKOTTIE_TOOL_MAX_FRAMES {
        frame_count = SKOTTIE_TOOL_MAX_FRAMES;
        fps = (frame_count as f64) / duration;
    }
    let fps_scale = native_fps / fps;

    Some(ToolRenderPlan {
        frame0,
        duration,
        fps,
        fps_scale,
        frame_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_property_key_and_node_stack() {
        assert_eq!(
            accept_property_key(false, "$", "$fill", "layer_0.$fill", ".Color"),
            Some("layer_0.$fill.Color".to_string())
        );
        assert_eq!(
            accept_property_key(true, "$", "$fill", "layer_0.$fill", ".Color"),
            Some("$fill".to_string())
        );
        assert_eq!(
            accept_property_key(false, "$", "fill", "layer_0.fill", ".Color"),
            None
        );

        let p = push_node_path("", "layer_0");
        assert_eq!(p, "layer_0");
        let p = push_node_path(&p, "fill_0");
        assert_eq!(p, "layer_0.fill_0");
        let p = pop_node_path(&p, "fill_0");
        assert_eq!(p, "layer_0");
        let p = pop_node_path(&p, "layer_0");
        assert_eq!(p, "");
    }

    #[test]
    fn test_utf8_navigation() {
        let s = "aé😀z".as_bytes();
        assert_eq!(next_utf8_index(s, 0), 1); // 'a'
        assert_eq!(next_utf8_index(s, 1), 3); // 'é' (2 bytes)
        assert_eq!(next_utf8_index(s, 3), 7); // '😀' (4 bytes)
        assert_eq!(next_utf8_index(s, 7), 8); // 'z'

        assert_eq!(prev_utf8_index(s, 8), 7);
        assert_eq!(prev_utf8_index(s, 7), 3);
        assert_eq!(prev_utf8_index(s, 3), 1);
        assert_eq!(prev_utf8_index(s, 1), 0);
    }

    #[test]
    fn test_text_editor_helpers() {
        assert_eq!(normalize_selection(5, 2), (2, 5));
        assert_eq!(normalize_selection(2, 5), (2, 5));

        let centers = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]];
        assert_eq!(closest_glyph_index(&centers, [11.0, 1.0]), 1);

        assert!(cursor_blink_visible(0));
        assert!(!cursor_blink_visible(500));
        assert!(cursor_blink_visible(1000));

        assert_eq!(cursor_glyph_index(0, 0, &[0, 1, 2]), 0);
        assert_eq!(cursor_glyph_index(2, 1, &[0, 1, 2]), 1);
        assert_eq!(cursor_glyph_index(9, 8, &[0, 1, 2]), 2);
    }

    #[test]
    fn test_preshape_and_tool_plan() {
        assert_eq!(preshaped_font_name("Roboto"), "Roboto_preshaped");
        assert_eq!(preshape_clamp_font_size(0.01), 0.1);
        assert_eq!(preshape_clamp_font_size(2000.0), 1296.0);
        assert_eq!(preshape_glyph_scale(50.0), 2.0);

        let (o, i) = quad_to_lottie_tangents([0.0, 0.0], [3.0, 6.0], [6.0, 0.0]);
        assert!((o[0] - 2.0).abs() < 1e-5 && (o[1] - 4.0).abs() < 1e-5);
        assert!((i[0] - (-2.0)).abs() < 1e-5 && (i[1] - 4.0).abs() < 1e-5);

        let plan = compute_tool_render_plan(0.0, 1.0, 2.0, 30.0, 0.0).unwrap();
        assert_eq!(plan.frame_count, 60);
        assert_eq!(plan.fps, 30.0);
        assert_eq!(plan.fps_scale, 1.0);
    }
}
