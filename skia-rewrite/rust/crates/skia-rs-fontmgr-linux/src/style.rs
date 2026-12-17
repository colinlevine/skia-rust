//! CSS3 font-style representation and matching (`SkFontStyle` / `SkFontStyleSet::matchStyleCSS3`).

/// Font weight constants matching `SkFontStyle::Weight`.
pub const WEIGHT_INVISIBLE: i32 = 0;
pub const WEIGHT_THIN: i32 = 100;
pub const WEIGHT_EXTRA_LIGHT: i32 = 200;
pub const WEIGHT_LIGHT: i32 = 300;
pub const WEIGHT_NORMAL: i32 = 400;
pub const WEIGHT_MEDIUM: i32 = 500;
pub const WEIGHT_SEMI_BOLD: i32 = 600;
pub const WEIGHT_BOLD: i32 = 700;
pub const WEIGHT_EXTRA_BOLD: i32 = 800;
pub const WEIGHT_BLACK: i32 = 900;
pub const WEIGHT_EXTRA_BLACK: i32 = 1000;

/// Font width constants matching `SkFontStyle::Width`.
pub const WIDTH_ULTRA_CONDENSED: i32 = 1;
pub const WIDTH_EXTRA_CONDENSED: i32 = 2;
pub const WIDTH_CONDENSED: i32 = 3;
pub const WIDTH_SEMI_CONDENSED: i32 = 4;
pub const WIDTH_NORMAL: i32 = 5;
pub const WIDTH_SEMI_EXPANDED: i32 = 6;
pub const WIDTH_EXPANDED: i32 = 7;
pub const WIDTH_EXTRA_EXPANDED: i32 = 8;
pub const WIDTH_ULTRA_EXPANDED: i32 = 9;

/// Font slant constants matching `SkFontStyle::Slant`.
pub const SLANT_UPRIGHT: u8 = 0;
pub const SLANT_ITALIC: u8 = 1;
pub const SLANT_OBLIQUE: u8 = 2;

/// Pure-Rust representation of `SkFontStyle`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct FontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::normal()
    }
}

impl FontStyle {
    /// Constructs a `FontStyle`, clamping fields identically to `SkFontStyle::SkFontStyle`.
    #[inline]
    pub const fn new(weight: i32, width: i32, slant: u8) -> Self {
        let w = if weight < WEIGHT_INVISIBLE {
            WEIGHT_INVISIBLE
        } else if weight > WEIGHT_EXTRA_BLACK {
            WEIGHT_EXTRA_BLACK
        } else {
            weight
        };
        let wd = if width < WIDTH_ULTRA_CONDENSED {
            WIDTH_ULTRA_CONDENSED
        } else if width > WIDTH_ULTRA_EXPANDED {
            WIDTH_ULTRA_EXPANDED
        } else {
            width
        };
        let s = if slant > SLANT_OBLIQUE {
            SLANT_OBLIQUE
        } else {
            slant
        };
        Self {
            weight: w,
            width: wd,
            slant: s,
        }
    }

    #[inline]
    pub const fn normal() -> Self {
        Self::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT)
    }

    #[inline]
    pub const fn bold() -> Self {
        Self::new(WEIGHT_BOLD, WIDTH_NORMAL, SLANT_UPRIGHT)
    }

    #[inline]
    pub const fn italic() -> Self {
        Self::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_ITALIC)
    }

    #[inline]
    pub const fn bold_italic() -> Self {
        Self::new(WEIGHT_BOLD, WIDTH_NORMAL, SLANT_ITALIC)
    }
}

/// Computes the CSS3 style-matching score matching `SkFontStyleSet::matchStyleCSS3` bit-for-bit.
#[inline]
pub fn css3_style_score(pattern: FontStyle, current: FontStyle) -> i32 {
    let pattern = FontStyle::new(pattern.weight, pattern.width, pattern.slant);
    let current = FontStyle::new(current.weight, current.width, current.slant);

    let mut score: i32 = 0;

    // CSS stretch / SkFontStyle::Width (highest priority).
    if pattern.width <= WIDTH_NORMAL {
        if current.width <= pattern.width {
            score += 10 - pattern.width + current.width;
        } else {
            score += 10 - current.width;
        }
    } else if current.width > pattern.width {
        score += 10 + pattern.width - current.width;
    } else {
        score += current.width;
    }
    score <<= 8;

    // CSS style / SkFontStyle::Slant.
    const SLANT_SCORE: [[i32; 3]; 3] = [
        // Upright, Italic, Oblique (current)
        [3, 1, 2], // Upright (pattern)
        [1, 3, 2], // Italic  (pattern)
        [1, 2, 3], // Oblique (pattern)
    ];
    score += SLANT_SCORE[pattern.slant as usize][current.slant as usize];
    score <<= 8;

    // CSS weight / SkFontStyle::Weight.
    if pattern.weight == current.weight {
        score += 1000;
    } else if pattern.weight < 400 {
        if current.weight <= pattern.weight {
            score += 1000 - pattern.weight + current.weight;
        } else {
            score += 1000 - current.weight;
        }
    } else if pattern.weight <= 500 {
        if current.weight >= pattern.weight && current.weight <= 500 {
            score += 1000 + pattern.weight - current.weight;
        } else if current.weight <= pattern.weight {
            score += 500 + current.weight;
        } else {
            score += 1000 - current.weight;
        }
    } else if current.weight > pattern.weight {
        score += 1000 + pattern.weight - current.weight;
    } else {
        score += current.weight;
    }

    score
}

/// Returns the index of the best-matching candidate according to `SkFontStyleSet::matchStyleCSS3`,
/// or `None` if `candidates` is empty.
///
/// On equal scores, the earliest index wins (strict `<` comparison matching upstream Skia).
pub fn match_style_css3(pattern: FontStyle, candidates: &[FontStyle]) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let mut best_score: i32 = 0;
    let mut best_index: usize = 0;
    for (i, &cur) in candidates.iter().enumerate() {
        let s = css3_style_score(pattern, cur);
        if best_score < s {
            best_score = s;
            best_index = i;
        }
    }
    Some(best_index)
}
