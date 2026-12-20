//! Resource ID generator matching `SkSVGDevice::ResourceBucket` and clip ID formatting.

use crate::format::{write_u32_hex_lower, write_u64_decimal};

#[inline]
fn write_prefixed_u32(prefix: &[u8], id: u32, buf: &mut [u8; 32]) -> usize {
    let plen = prefix.len();
    buf[..plen].copy_from_slice(prefix);
    plen + write_u64_decimal(id as u64, &mut buf[plen..])
}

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

    #[inline]
    pub fn next_gradient_id(&mut self, buf: &mut [u8; 32]) -> usize {
        let id = self.gradient_count;
        self.gradient_count = self.gradient_count.wrapping_add(1);
        write_prefixed_u32(b"gradient_", id, buf)
    }

    #[inline]
    pub fn next_path_id(&mut self, buf: &mut [u8; 32]) -> usize {
        let id = self.path_count;
        self.path_count = self.path_count.wrapping_add(1);
        write_prefixed_u32(b"path_", id, buf)
    }

    #[inline]
    pub fn next_image_id(&mut self, buf: &mut [u8; 32]) -> usize {
        let id = self.image_count;
        self.image_count = self.image_count.wrapping_add(1);
        write_prefixed_u32(b"img_", id, buf)
    }

    #[inline]
    pub fn next_color_filter_id(&mut self, buf: &mut [u8; 32]) -> usize {
        let id = self.color_filter_count;
        self.color_filter_count = self.color_filter_count.wrapping_add(1);
        write_prefixed_u32(b"cfilter_", id, buf)
    }

    #[inline]
    pub fn next_pattern_id(&mut self, buf: &mut [u8; 32]) -> usize {
        let id = self.pattern_count;
        self.pattern_count = self.pattern_count.wrapping_add(1);
        write_prefixed_u32(b"pattern_", id, buf)
    }

    pub fn add_gradient(&mut self) -> String {
        let mut buf = [0u8; 32];
        let n = self.next_gradient_id(&mut buf);
        String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
    }

    pub fn add_path(&mut self) -> String {
        let mut buf = [0u8; 32];
        let n = self.next_path_id(&mut buf);
        String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
    }

    pub fn add_image(&mut self) -> String {
        let mut buf = [0u8; 32];
        let n = self.next_image_id(&mut buf);
        String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
    }

    pub fn add_color_filter(&mut self) -> String {
        let mut buf = [0u8; 32];
        let n = self.next_color_filter_id(&mut buf);
        String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
    }

    pub fn add_pattern(&mut self) -> String {
        let mut buf = [0u8; 32];
        let n = self.next_pattern_id(&mut buf);
        String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
    }
}

/// Zero-alloc clipPath ID matching `SkStringPrintf("cl_%x", gen_id)`.
#[inline]
pub fn format_clip_id_buf(gen_id: u32, buf: &mut [u8; 32]) -> usize {
    buf[0] = b'c';
    buf[1] = b'l';
    buf[2] = b'_';
    3 + write_u32_hex_lower(gen_id, &mut buf[3..])
}

/// Zero-alloc `url(#id)` formatter.
#[inline]
pub fn format_url_ref_buf(id: &[u8], buf: &mut [u8; 40]) -> usize {
    buf[..5].copy_from_slice(b"url(#");
    let n = id.len().min(34);
    buf[5..5 + n].copy_from_slice(&id[..n]);
    buf[5 + n] = b')';
    6 + n
}

/// Zero-alloc `#id` formatter.
#[inline]
pub fn format_hash_ref_buf(id: &[u8], buf: &mut [u8; 40]) -> usize {
    buf[0] = b'#';
    let n = id.len().min(39);
    buf[1..1 + n].copy_from_slice(&id[..n]);
    1 + n
}

/// Formats a clipPath ID matching `SkStringPrintf("cl_%x", gen_id)`.
#[inline]
pub fn format_clip_id(gen_id: u32) -> String {
    let mut buf = [0u8; 32];
    let n = format_clip_id_buf(gen_id, &mut buf);
    String::from_utf8(buf[..n].to_vec()).unwrap_or_default()
}

/// Formats an SVG `url(#id)` reference.
#[inline]
pub fn format_url_ref(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 6);
    out.push_str("url(#");
    out.push_str(id);
    out.push(')');
    out
}

/// Formats an SVG `#id` xlink:href reference.
#[inline]
pub fn format_hash_ref(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 1);
    out.push('#');
    out.push_str(id);
    out
}
