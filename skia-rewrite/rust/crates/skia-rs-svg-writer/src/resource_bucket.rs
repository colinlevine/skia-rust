//! Resource ID generator matching `SkSVGDevice::ResourceBucket` and clip ID formatting.

/// Serves unique sequential SVG resource IDs matching `SkSVGDevice::ResourceBucket`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ResourceBucket {
    gradient_count: u32,
    path_count: u32,
    image_count: u32,
    pattern_count: u32,
    color_filter_count: u32,
}

impl ResourceBucket {
    pub const fn new() -> Self {
        Self {
            gradient_count: 0,
            path_count: 0,
            image_count: 0,
            pattern_count: 0,
            color_filter_count: 0,
        }
    }

    pub fn add_gradient(&mut self) -> String {
        let id = self.gradient_count;
        self.gradient_count = self.gradient_count.wrapping_add(1);
        format!("gradient_{}", id)
    }

    pub fn add_path(&mut self) -> String {
        let id = self.path_count;
        self.path_count = self.path_count.wrapping_add(1);
        format!("path_{}", id)
    }

    pub fn add_image(&mut self) -> String {
        let id = self.image_count;
        self.image_count = self.image_count.wrapping_add(1);
        format!("img_{}", id)
    }

    pub fn add_color_filter(&mut self) -> String {
        let id = self.color_filter_count;
        self.color_filter_count = self.color_filter_count.wrapping_add(1);
        format!("cfilter_{}", id)
    }

    pub fn add_pattern(&mut self) -> String {
        let id = self.pattern_count;
        self.pattern_count = self.pattern_count.wrapping_add(1);
        format!("pattern_{}", id)
    }
}

/// Formats a clipPath ID matching `SkStringPrintf("cl_%x", gen_id)`.
#[inline]
pub fn format_clip_id(gen_id: u32) -> String {
    format!("cl_{:x}", gen_id)
}

/// Formats an SVG `url(#id)` reference.
#[inline]
pub fn format_url_ref(id: &str) -> String {
    format!("url(#{})", id)
}

/// Formats an SVG `#id` xlink:href reference.
#[inline]
pub fn format_hash_ref(id: &str) -> String {
    format!("#{}", id)
}
