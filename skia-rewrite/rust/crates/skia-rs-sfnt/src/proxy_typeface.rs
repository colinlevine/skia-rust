//! Proxy typeface and scaler-context delegation logic.
//!
//! Direct safe Rust port of `src/ports/SkTypeface_proxy.cpp`.

/// Operations delegated by `SkTypeface_proxy` to its wrapped `fRealTypeface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ProxyTypefaceOp {
    GetUpem = 0,
    OpenStream = 1,
    MakeClone = 2,
    GlyphMaskNeedsCurrentColor = 3,
    GetVariationDesignPosition = 4,
    GetVariationDesignParameters = 5,
    GetFontStyle = 6,
    GetFixedPitch = 7,
    GetFamilyName = 8,
    GetPostScriptName = 9,
    GetResourceName = 10,
    CreateFamilyNameIterator = 11,
    GetTableTags = 12,
    GetTableData = 13,
    CreateScalerContext = 14,
    FilterRec = 15,
    GetFontDescriptor = 16,
    GetGlyphToUnicodeMap = 17,
    GetPostScriptGlyphNames = 18,
    GetAdvancedMetrics = 19,
    CharsToGlyphs = 20,
    CountGlyphs = 21,
    GetCtFontRef = 22,
    GetKerningPairAdjustments = 23,
}

/// Operations delegated by `SkScalerContext_proxy` to its wrapped `fRealScalerContext`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ProxyScalerOp {
    GenerateMetrics = 0,
    GenerateImage = 1,
    GeneratePath = 2,
    GenerateDrawable = 3,
    GenerateFontMetrics = 4,
}

/// Pure-Rust trait representing a typeface wrapped by [`ProxyTypeface`].
pub trait TypefaceDelegate {
    fn get_upem(&self) -> i32;
    fn glyph_mask_needs_current_color(&self) -> bool;
    fn get_font_style(&self) -> i32;
    fn get_fixed_pitch(&self) -> bool;
    fn get_family_name(&self) -> String;
    fn get_postscript_name(&self) -> Option<String>;
    fn get_resource_name(&self) -> (i32, Option<String>);
    fn count_glyphs(&self) -> i32;
    fn chars_to_glyphs(&self, chars: &[i32], out: &mut [u16]);
    fn glyph_to_unicode_map(&self, out: &mut [i32]);
    fn get_table_tags(&self, out: &mut [u32]) -> i32;
    fn get_table_data(&self, tag: u32, offset: usize, out: &mut [u8]) -> usize;
    fn get_kerning_pair_adjustments(&self, glyphs: &[u16], out: &mut [i32]) -> bool;
}

/// Pure-Rust proxy typeface forwarding all queries to `real_typeface`.
#[derive(Debug, Clone)]
pub struct ProxyTypeface<T> {
    real_typeface: T,
    style: i32,
    is_fixed_pitch: bool,
}

impl<T> ProxyTypeface<T> {
    pub fn new(real_typeface: T, style: i32, is_fixed_pitch: bool) -> Self {
        Self {
            real_typeface,
            style,
            is_fixed_pitch,
        }
    }

    pub fn inner(&self) -> &T {
        &self.real_typeface
    }

    pub fn proxy_style(&self) -> i32 {
        self.style
    }

    pub fn proxy_is_fixed_pitch(&self) -> bool {
        self.is_fixed_pitch
    }
}

impl<T: TypefaceDelegate> TypefaceDelegate for ProxyTypeface<T> {
    fn get_upem(&self) -> i32 {
        self.real_typeface.get_upem()
    }

    fn glyph_mask_needs_current_color(&self) -> bool {
        self.real_typeface.glyph_mask_needs_current_color()
    }

    fn get_font_style(&self) -> i32 {
        self.real_typeface.get_font_style()
    }

    fn get_fixed_pitch(&self) -> bool {
        self.real_typeface.get_fixed_pitch()
    }

    fn get_family_name(&self) -> String {
        self.real_typeface.get_family_name()
    }

    fn get_postscript_name(&self) -> Option<String> {
        self.real_typeface.get_postscript_name()
    }

    fn get_resource_name(&self) -> (i32, Option<String>) {
        self.real_typeface.get_resource_name()
    }

    fn count_glyphs(&self) -> i32 {
        self.real_typeface.count_glyphs()
    }

    fn chars_to_glyphs(&self, chars: &[i32], out: &mut [u16]) {
        self.real_typeface.chars_to_glyphs(chars, out);
    }

    fn glyph_to_unicode_map(&self, out: &mut [i32]) {
        self.real_typeface.glyph_to_unicode_map(out);
    }

    fn get_table_tags(&self, out: &mut [u32]) -> i32 {
        self.real_typeface.get_table_tags(out)
    }

    fn get_table_data(&self, tag: u32, offset: usize, out: &mut [u8]) -> usize {
        self.real_typeface.get_table_data(tag, offset, out)
    }

    fn get_kerning_pair_adjustments(&self, glyphs: &[u16], out: &mut [i32]) -> bool {
        self.real_typeface
            .get_kerning_pair_adjustments(glyphs, out)
    }
}

/// Pure-Rust trait representing a scaler context wrapped by [`ProxyScalerContext`].
pub trait ScalerContextDelegate {
    type Metrics;
    type Path;
    type Drawable;
    type FontMetrics;

    fn generate_metrics(&mut self, gid: u16) -> Self::Metrics;
    fn generate_image(&mut self, gid: u16, buffer: &mut [u8]);
    fn generate_path(&mut self, gid: u16) -> Option<Self::Path>;
    fn generate_drawable(&mut self, gid: u16) -> Option<Self::Drawable>;
    fn generate_font_metrics(&mut self) -> Self::FontMetrics;
}

/// Pure-Rust proxy scaler context forwarding all operations to `real_context`.
#[derive(Debug, Clone)]
pub struct ProxyScalerContext<S> {
    real_context: S,
}

impl<S> ProxyScalerContext<S> {
    pub fn new(real_context: S) -> Self {
        Self { real_context }
    }

    pub fn inner(&self) -> &S {
        &self.real_context
    }
}

impl<S: ScalerContextDelegate> ScalerContextDelegate for ProxyScalerContext<S> {
    type Metrics = S::Metrics;
    type Path = S::Path;
    type Drawable = S::Drawable;
    type FontMetrics = S::FontMetrics;

    fn generate_metrics(&mut self, gid: u16) -> Self::Metrics {
        self.real_context.generate_metrics(gid)
    }

    fn generate_image(&mut self, gid: u16, buffer: &mut [u8]) {
        self.real_context.generate_image(gid, buffer);
    }

    fn generate_path(&mut self, gid: u16) -> Option<Self::Path> {
        self.real_context.generate_path(gid)
    }

    fn generate_drawable(&mut self, gid: u16) -> Option<Self::Drawable> {
        self.real_context.generate_drawable(gid)
    }

    fn generate_font_metrics(&mut self) -> Self::FontMetrics {
        self.real_context.generate_font_metrics()
    }
}
