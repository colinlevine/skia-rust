//! Safe Rust port of `src/gpu/ganesh/gl/GrGLUtil.cpp`, `src/gpu/ganesh/gl/GrGLGLSL.cpp`,
//! and `src/gpu/ganesh/gl/GrGLTypesPriv.cpp`.

use skia_rs_ganesh_core::types::{
    ALPHA_CHANNEL_FLAG, GRAY_ALPHA_CHANNEL_FLAGS, GRAY_CHANNEL_FLAG, RED_CHANNEL_FLAG,
    RGBA_CHANNEL_FLAGS, RGB_CHANNEL_FLAGS, RG_CHANNEL_FLAGS,
};

use crate::gl_constants::{
    gl_driver_ver, gl_major_ver, gl_minor_ver, gl_ver, glsl_ver, GlslGeneration, GrGLAngleBackend,
    GrGLDriver, GrGLDriverVersion, GrGLFormat, GrGLRenderer, GrGLSLVersion, GrGLStandard,
    GrGLVendor, GrGLVersion, GR_GLSL_INVALID_VER, GR_GL_ALPHA8, GR_GL_ALWAYS, GR_GL_BGRA8,
    GR_GL_COMPRESSED_ETC1_RGB8, GR_GL_COMPRESSED_RGB8_ETC2, GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT,
    GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT, GR_GL_DEPTH24_STENCIL8, GR_GL_DRIVER_UNKNOWN_VER,
    GR_GL_EQUAL, GR_GL_GEQUAL, GR_GL_GREATER, GR_GL_INVALID_VER, GR_GL_LEQUAL, GR_GL_LESS,
    GR_GL_LINEAR, GR_GL_LUMINANCE16F, GR_GL_LUMINANCE8, GR_GL_LUMINANCE8_ALPHA8,
    GR_GL_NEAREST_MIPMAP_LINEAR, GR_GL_NEVER, GR_GL_NOTEQUAL, GR_GL_R16, GR_GL_R16F, GR_GL_R8,
    GR_GL_REPEAT, GR_GL_RG16, GR_GL_RG16F, GR_GL_RG8, GR_GL_RGB10_A2, GR_GL_RGB565, GR_GL_RGB8,
    GR_GL_RGBA16, GR_GL_RGBA16F, GR_GL_RGBA32F, GR_GL_RGBA4, GR_GL_RGBA8, GR_GL_RGBX8,
    GR_GL_SRGB8_ALPHA8, GR_GL_STENCIL_INDEX16, GR_GL_STENCIL_INDEX8,
};

// ============================================================================
// Exact sscanf-compatible scanner helper
// ============================================================================

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scanner<'a> {
    #[inline]
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    #[inline]
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    /// Matches a literal string. Any ASCII space `' '` in `pat` consumes zero or more
    /// whitespace bytes, matching C `sscanf` whitespace directive semantics.
    fn lit(&mut self, pat: &str) -> bool {
        for &b in pat.as_bytes() {
            if b == b' ' {
                self.skip_ws();
            } else {
                if self.pos >= self.bytes.len() || self.bytes[self.pos] != b {
                    return false;
                }
                self.pos += 1;
            }
        }
        true
    }

    /// Matches `%d`: skips leading whitespace, reads optional sign and decimal digits.
    fn int_d(&mut self) -> Option<i32> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let start = self.pos;
        let mut neg = false;
        if self.bytes[self.pos] == b'-' {
            neg = true;
            self.pos += 1;
        } else if self.bytes[self.pos] == b'+' {
            self.pos += 1;
        }
        let digit_start = self.pos;
        let mut val: i64 = 0;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            val = val
                .saturating_mul(10)
                .saturating_add((self.bytes[self.pos] - b'0') as i64);
            self.pos += 1;
        }
        if self.pos == digit_start {
            self.pos = start;
            return None;
        }
        if neg {
            val = -val;
        }
        Some(val as i32)
    }

    /// Matches `%i`: skips leading whitespace, handles `0x`/`0X` hex, `0` octal, or decimal.
    fn int_i(&mut self) -> Option<i32> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let start = self.pos;
        let mut neg = false;
        if self.bytes[self.pos] == b'-' {
            neg = true;
            self.pos += 1;
        } else if self.bytes[self.pos] == b'+' {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            self.pos = start;
            return None;
        }
        let (radix, digit_start) = if self.bytes[self.pos] == b'0' {
            if self.pos + 1 < self.bytes.len()
                && (self.bytes[self.pos + 1] == b'x' || self.bytes[self.pos + 1] == b'X')
            {
                self.pos += 2;
                (16u32, self.pos)
            } else {
                // Octal (leading '0' itself counts as a valid digit)
                (8u32, self.pos)
            }
        } else {
            (10u32, self.pos)
        };
        let mut val: i64 = 0;
        let mut count = 0usize;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a' + 10) as u32,
                b'A'..=b'F' => (b - b'A' + 10) as u32,
                _ => break,
            };
            if d >= radix {
                break;
            }
            val = val.saturating_mul(radix as i64).saturating_add(d as i64);
            self.pos += 1;
            count += 1;
        }
        if count == 0 {
            if radix == 16 && self.pos == digit_start {
                // "0x" followed by non-hex: C sscanf parses '0' and stops before 'x'
                self.pos = digit_start - 1;
                return Some(0);
            }
            self.pos = start;
            return None;
        }
        if neg {
            val = -val;
        }
        Some(val as i32)
    }

    /// Matches `%c`: reads 1 raw byte without skipping whitespace.
    fn char_c(&mut self) -> Option<u8> {
        if self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    /// Matches `%<max_len>s`: skips whitespace, reads up to `max_len` non-whitespace bytes.
    fn str_s(&mut self, max_len: usize) -> Option<&'a [u8]> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.pos - start) < max_len
            && !self.bytes[self.pos].is_ascii_whitespace()
        {
            self.pos += 1;
        }
        if self.pos == start {
            None
        } else {
            Some(&self.bytes[start..self.pos])
        }
    }
}

// ============================================================================
// Version & Standard String Parsing (GrGLUtil.cpp)
// ============================================================================

/// Mirrors `GrGLGetStandardInUseFromString`.
pub fn gl_get_standard_in_use_from_string(version_string: &str) -> GrGLStandard {
    // check for desktop: "%d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.int_d().is_some() && s.lit(".") && s.int_d().is_some() {
            return GrGLStandard::Gl;
        }
    }
    // WebGL: "OpenGL ES %d.%d (WebGL %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES ")
            && s.int_d().is_some()
            && s.lit(".")
            && s.int_d().is_some()
            && s.lit(" (WebGL ")
            && s.int_d().is_some()
            && s.lit(".")
            && s.int_d().is_some()
        {
            return GrGLStandard::WebGl;
        }
    }
    // check for ES 1: "OpenGL ES-%c%c %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES-")
            && s.char_c().is_some()
            && s.char_c().is_some()
            && s.lit(" ")
            && s.int_d().is_some()
            && s.lit(".")
            && s.int_d().is_some()
        {
            // we no longer support ES1.
            return GrGLStandard::None;
        }
    }
    // check for ES2+: "OpenGL ES %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES ") && s.int_d().is_some() && s.lit(".") && s.int_d().is_some() {
            return GrGLStandard::Gles;
        }
    }
    GrGLStandard::None
}

/// Mirrors `GrGLGetVersionFromString`.
pub fn gl_get_version_from_string(version_string: &str) -> GrGLVersion {
    // check for mesa: "%d.%d Mesa %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if let Some(major) = s.int_d() {
            if s.lit(".") {
                if let Some(minor) = s.int_d() {
                    if s.lit(" Mesa ")
                        && s.int_d().is_some()
                        && s.lit(".")
                        && s.int_d().is_some()
                    {
                        return gl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    // "%d.%d"
    {
        let mut s = Scanner::new(version_string);
        if let Some(major) = s.int_d() {
            if s.lit(".") {
                if let Some(minor) = s.int_d() {
                    return gl_ver(major as u32, minor as u32);
                }
            }
        }
    }
    // WebGL: "OpenGL ES %d.%d (WebGL %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES ")
            && s.int_d().is_some()
            && s.lit(".")
            && s.int_d().is_some()
            && s.lit(" (WebGL ")
        {
            if let Some(major) = s.int_d() {
                if s.lit(".") {
                    if let Some(minor) = s.int_d() {
                        return gl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    // "OpenGL ES-%c%c %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES-") && s.char_c().is_some() && s.char_c().is_some() && s.lit(" ") {
            if let Some(major) = s.int_d() {
                if s.lit(".") {
                    if let Some(minor) = s.int_d() {
                        return gl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    // "OpenGL ES %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES ") {
            if let Some(major) = s.int_d() {
                if s.lit(".") {
                    if let Some(minor) = s.int_d() {
                        return gl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    GR_GL_INVALID_VER
}

/// Mirrors `get_glsl_version` in `GrGLUtil.cpp`.
pub fn gl_get_glsl_version_from_string(version_string: &str, is_android: bool) -> GrGLSLVersion {
    // "%d.%d"
    {
        let mut s = Scanner::new(version_string);
        if let Some(major) = s.int_d() {
            if s.lit(".") {
                if let Some(minor) = s.int_d() {
                    return glsl_ver(major as u32, minor as u32);
                }
            }
        }
    }
    // "OpenGL ES GLSL ES %d.%d"
    {
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES GLSL ES ") {
            if let Some(major) = s.int_d() {
                if s.lit(".") {
                    if let Some(minor) = s.int_d() {
                        return glsl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    if is_android {
        // "OpenGL ES GLSL %d.%d"
        let mut s = Scanner::new(version_string);
        if s.lit("OpenGL ES GLSL ") {
            if let Some(major) = s.int_d() {
                if s.lit(".") {
                    if let Some(minor) = s.int_d() {
                        return glsl_ver(major as u32, minor as u32);
                    }
                }
            }
        }
    }
    GR_GLSL_INVALID_VER
}

/// Mirrors `get_vendor` in `GrGLUtil.cpp`.
pub fn gl_get_vendor(vendor_string: &str) -> GrGLVendor {
    match vendor_string {
        "ARM" => GrGLVendor::Arm,
        "Google Inc." => GrGLVendor::Google,
        "Imagination Technologies" => GrGLVendor::Imagination,
        "Intel" => GrGLVendor::Intel,
        "Qualcomm" | "freedreno" => GrGLVendor::Qualcomm,
        "NVIDIA Corporation" => GrGLVendor::Nvidia,
        "ATI Technologies Inc." => GrGLVendor::Ati,
        "Apple" => GrGLVendor::Apple,
        s if s.starts_with("Intel ") => GrGLVendor::Intel,
        _ => GrGLVendor::Other,
    }
}

/// Mirrors `get_renderer` in `GrGLUtil.cpp`.
pub fn gl_get_renderer(renderer_string: &str, has_nv_path_rendering: bool) -> GrGLRenderer {
    if renderer_string.starts_with("NVIDIA Tegra") {
        return if has_nv_path_rendering {
            GrGLRenderer::Tegra
        } else {
            GrGLRenderer::TegraPreK1
        };
    }
    {
        let mut s = Scanner::new(renderer_string);
        if s.lit("PowerVR SGX 54") {
            if let Some(last_digit) = s.int_d() {
                if (0..=9).contains(&last_digit) {
                    return GrGLRenderer::PowerVR54x;
                }
            }
        }
    }
    if renderer_string.contains("PowerVR B-Series") {
        return GrGLRenderer::PowerVRBSeries;
    }
    if renderer_string.starts_with("Apple A4")
        || renderer_string.starts_with("Apple A5")
        || renderer_string.starts_with("Apple A6")
    {
        return GrGLRenderer::PowerVR54x;
    }
    if renderer_string.starts_with("PowerVR Rogue")
        || renderer_string.starts_with("Apple A7")
        || renderer_string.starts_with("Apple A8")
    {
        return GrGLRenderer::PowerVRRogue;
    }
    let adreno_num = {
        let mut s = Scanner::new(renderer_string);
        if s.lit("Adreno (TM) ") {
            s.int_d()
        } else {
            None
        }
    }
    .or_else(|| {
        let mut s = Scanner::new(renderer_string);
        if s.lit("FD") {
            s.int_d()
        } else {
            None
        }
    });
    if let Some(adreno) = adreno_num {
        if adreno >= 300 {
            if adreno < 400 {
                return GrGLRenderer::Adreno3xx;
            }
            if adreno < 500 {
                return if adreno >= 430 {
                    GrGLRenderer::Adreno430
                } else {
                    GrGLRenderer::Adreno4xxOther
                };
            }
            if adreno < 600 {
                return if adreno == 530 {
                    GrGLRenderer::Adreno530
                } else {
                    GrGLRenderer::Adreno5xxOther
                };
            }
            if adreno < 700 {
                return match adreno {
                    615 => GrGLRenderer::Adreno615,
                    620 => GrGLRenderer::Adreno620,
                    621 => GrGLRenderer::Adreno621,
                    630 => GrGLRenderer::Adreno630,
                    640 => GrGLRenderer::Adreno640,
                    _ => GrGLRenderer::Adreno6xxOther,
                };
            }
        }
    }

    if let Some(idx) = renderer_string.find("Intel") {
        let intel_string = &renderer_string[idx..];
        if intel_string == "Intel Iris OpenGL Engine"
            || intel_string == "Intel Iris Pro OpenGL Engine"
        {
            return GrGLRenderer::IntelHaswell;
        }
        if intel_string.contains("Sandybridge") {
            return GrGLRenderer::IntelSandyBridge;
        }
        if intel_string.contains("Bay Trail") {
            return GrGLRenderer::IntelValleyView;
        }
        if intel_string.contains("RKL") {
            return GrGLRenderer::IntelRocketLake;
        }
        if intel_string.contains("TGL") {
            return GrGLRenderer::IntelTigerLake;
        }
        if intel_string.contains("ADL") || intel_string.contains("AlderLake") {
            return GrGLRenderer::IntelAlderLake;
        }
        if intel_string.contains("Xe") {
            return GrGLRenderer::IntelTigerLake;
        }
        if let Some(gfx_idx) = intel_string.find("Graphics") {
            let intel_gfx_string = &intel_string[gfx_idx..];
            let intel_num = {
                let mut s = Scanner::new(intel_gfx_string);
                if s.lit("Graphics ") {
                    s.int_d()
                } else {
                    None
                }
            }
            .or_else(|| {
                let mut s = Scanner::new(intel_gfx_string);
                if s.lit("Graphics P") {
                    s.int_d()
                } else {
                    None
                }
            });
            if let Some(intel_number) = intel_num {
                if intel_number == 2000 || intel_number == 3000 {
                    return GrGLRenderer::IntelSandyBridge;
                }
                if intel_number == 2500 || intel_number == 4000 {
                    return GrGLRenderer::IntelIvyBridge;
                }
                if (4200..=5200).contains(&intel_number) {
                    return GrGLRenderer::IntelHaswell;
                }
                if (400..=405).contains(&intel_number) {
                    return GrGLRenderer::IntelCherryView;
                }
                if (5300..=6300).contains(&intel_number) {
                    return GrGLRenderer::IntelBroadwell;
                }
                if (500..=505).contains(&intel_number) {
                    return GrGLRenderer::IntelApolloLake;
                }
                if (510..=580).contains(&intel_number) {
                    return GrGLRenderer::IntelSkyLake;
                }
                if (600..=605).contains(&intel_number) {
                    return GrGLRenderer::IntelGeminiLake;
                }
                if intel_number == 610 || intel_number == 630 {
                    return if intel_string.contains("UHD") {
                        GrGLRenderer::IntelCoffeeLake
                    } else {
                        GrGLRenderer::IntelKabyLake
                    };
                }
                if (610..=650).contains(&intel_number) {
                    return GrGLRenderer::IntelKabyLake;
                }
                if intel_number == 655 {
                    return GrGLRenderer::IntelCoffeeLake;
                }
                if (710..=770).contains(&intel_number) {
                    return GrGLRenderer::IntelTigerLake;
                }
                if (910..=950).contains(&intel_number) {
                    return GrGLRenderer::IntelIceLake;
                }
            }
        }
    }

    if let Some(idx) = renderer_string.find("Radeon ") {
        let mut amd_string = &renderer_string[idx + "Radeon ".len()..];
        if let Some(stripped) = amd_string.strip_prefix("(TM) ") {
            amd_string = stripped;
        }
        {
            let mut s = Scanner::new(amd_string);
            if s.lit("R9 M3") {
                if let (Some(c0), Some(c1)) = (s.char_c(), s.char_c()) {
                    if c0.is_ascii_digit() && c1.is_ascii_digit() {
                        return GrGLRenderer::AmdRadeonR9M3xx;
                    }
                }
            }
        }
        {
            let mut s = Scanner::new(amd_string);
            if s.lit("R9 M4") {
                if let (Some(c0), Some(c1)) = (s.char_c(), s.char_c()) {
                    if c0.is_ascii_digit() && c1.is_ascii_digit() {
                        return GrGLRenderer::AmdRadeonR9M4xx;
                    }
                }
            }
        }
        {
            let mut s = Scanner::new(amd_string);
            if s.lit("HD 7") {
                if let (Some(c0), Some(c1), Some(c2)) = (s.char_c(), s.char_c(), s.char_c()) {
                    if s.lit(" Series")
                        && c0.is_ascii_digit()
                        && c1.is_ascii_digit()
                        && c2.is_ascii_digit()
                    {
                        return GrGLRenderer::AmdRadeonHD7xxx;
                    }
                }
            }
        }
        {
            let mut s = Scanner::new(amd_string);
            if s.lit("Pro 5") {
                if let (Some(c0), Some(c1), Some(c2)) = (s.char_c(), s.char_c(), s.char_c()) {
                    if c0.is_ascii_digit() && c1.is_ascii_digit() && c2.is_ascii_digit() {
                        return GrGLRenderer::AmdRadeonPro5xxx;
                    }
                }
            }
        }
        {
            let mut s = Scanner::new(amd_string);
            if s.lit("Pro Vega ") && s.int_i().is_some() {
                return GrGLRenderer::AmdRadeonProVegaxx;
            }
        }
    }

    if renderer_string.contains("llvmpipe") {
        return GrGLRenderer::GalliumLlvm;
    }
    if renderer_string.contains("Android Emulator") {
        return GrGLRenderer::AndroidEmulator;
    }
    if renderer_string.starts_with("Mali-G") {
        return GrGLRenderer::MaliG;
    }
    if renderer_string.starts_with("Mali-T") {
        return GrGLRenderer::MaliT;
    }
    {
        let mut s = Scanner::new(renderer_string);
        if s.lit("Mali-") {
            if let Some(mali400_num) = s.int_d() {
                if (400..500).contains(&mali400_num) {
                    return GrGLRenderer::Mali4xx;
                }
            }
        }
    }
    if renderer_string.starts_with("Apple") {
        return GrGLRenderer::Apple;
    }
    if renderer_string.contains("WebGL") {
        return GrGLRenderer::WebGl;
    }
    GrGLRenderer::Other
}

/// Mirrors `is_commamd_buffer` in `GrGLUtil.cpp`.
pub fn gl_is_command_buffer(renderer_string: &str, version_string: &str) -> bool {
    if renderer_string == "Chromium" {
        return true;
    }
    let mut s = Scanner::new(version_string);
    if s.lit("OpenGL ES ") && s.int_d().is_some() && s.lit(".") && s.int_d().is_some() && s.lit(" ")
    {
        if let Some(suffix) = s.str_s(8) {
            return suffix == b"Chromium";
        }
    }
    false
}

/// Mirrors `is_virgl` in `GrGLUtil.cpp`.
#[inline]
pub fn gl_is_virgl(renderer_string: &str) -> bool {
    renderer_string.contains("virgl")
}

/// Mirrors `get_driver_and_version` in `GrGLUtil.cpp`.
pub fn gl_get_driver_and_version(
    standard: GrGLStandard,
    vendor: GrGLVendor,
    vendor_string: &str,
    renderer_string: &str,
    version_string: &str,
) -> (GrGLDriver, GrGLDriverVersion) {
    let mut driver = GrGLDriver::Unknown;
    let mut driver_version = GR_GL_DRIVER_UNKNOWN_VER;

    if vendor_string == "freedreno" {
        driver = GrGLDriver::Freedreno;
    } else if standard.is_gl() {
        if vendor == GrGLVendor::Nvidia {
            driver = GrGLDriver::Nvidia;
            let mut s = Scanner::new(version_string);
            if s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" NVIDIA ")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                        }
                    }
                }
            }
        } else {
            let parsed = {
                let mut s = Scanner::new(version_string);
                if s.int_d().is_some() && s.lit(".") && s.int_d().is_some() && s.lit(" Mesa ") {
                    match (s.int_d(), s.lit("."), s.int_d()) {
                        (Some(dmaj), true, Some(dmin)) => Some((dmaj, dmin)),
                        _ => None,
                    }
                } else {
                    None
                }
            }
            .or_else(|| {
                let mut s = Scanner::new(version_string);
                if s.int_d().is_some()
                    && s.lit(".")
                    && s.int_d().is_some()
                    && s.lit(" (Core Profile) Mesa ")
                {
                    match (s.int_d(), s.lit("."), s.int_d()) {
                        (Some(dmaj), true, Some(dmin)) => Some((dmaj, dmin)),
                        _ => None,
                    }
                } else {
                    None
                }
            });
            if let Some((dmaj, dmin)) = parsed {
                driver = GrGLDriver::Mesa;
                driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
            }
        }
    } else if standard == GrGLStandard::Gles {
        if vendor == GrGLVendor::Nvidia {
            driver = GrGLDriver::Nvidia;
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" NVIDIA ")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                        }
                    }
                }
            }
        } else if vendor == GrGLVendor::Imagination {
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" build ")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            if s.lit("@") && s.int_d().is_some() {
                                driver = GrGLDriver::Imagination;
                                driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                            }
                        }
                    }
                }
            }
        } else {
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" Mesa ")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            driver = GrGLDriver::Mesa;
                            driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                        }
                    }
                }
            }
        }
    }

    if driver == GrGLDriver::Unknown {
        if vendor == GrGLVendor::Intel {
            driver = GrGLDriver::Intel;
            let mut s = Scanner::new(version_string);
            if s.int_d().is_some() && s.lit(".") && s.int_d().is_some() && s.lit(" INTEL-") {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            if s.lit(".") {
                                if let Some(dpt) = s.int_d() {
                                    driver_version =
                                        gl_driver_ver(dmaj as u64, dmin as u64, dpt as u64);
                                }
                            }
                        }
                    }
                }
            }
        } else if vendor == GrGLVendor::Qualcomm {
            driver = GrGLDriver::Qualcomm;
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" V@")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                        }
                    }
                }
            }
        } else if vendor == GrGLVendor::Imagination {
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" build ")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".") {
                        if let Some(dmin) = s.int_d() {
                            if s.lit("@") && s.int_d().is_some() {
                                // Matches Skia C++: only driverVersion is updated here.
                                driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                            }
                        }
                    }
                }
            }
        } else if vendor == GrGLVendor::Arm {
            let mut s = Scanner::new(version_string);
            if s.lit("OpenGL ES ")
                && s.int_d().is_some()
                && s.lit(".")
                && s.int_d().is_some()
                && s.lit(" v")
            {
                if let Some(dmaj) = s.int_d() {
                    if s.lit(".r") {
                        if let Some(dmin) = s.int_d() {
                            if s.lit("p")
                                && s.int_d().is_some()
                                && s.lit("-")
                                && s.int_d().is_some()
                                && s.lit("rel")
                            {
                                driver = GrGLDriver::Arm;
                                driver_version = gl_driver_ver(dmaj as u64, dmin as u64, 0);
                            }
                        }
                    }
                }
            }
        } else if vendor == GrGLVendor::Apple {
            let mut s = Scanner::new(version_string);
            if s.int_d().is_some() && s.lit(".") && s.int_d().is_some() && s.lit(" Metal - ") {
                if let Some(dmaj) = s.int_d() {
                    driver = GrGLDriver::Apple;
                    driver_version = gl_driver_ver(dmaj as u64, 0, 0);
                }
            }
        } else if renderer_string.starts_with("Android Emulator OpenGL ES Translator") {
            driver = GrGLDriver::AndroidEmulator;
        }
    }

    (driver, driver_version)
}

/// Mirrors `get_angle_backend` in `GrGLUtil.cpp`.
pub fn gl_get_angle_backend(renderer_string: &str) -> (GrGLAngleBackend, &str) {
    const HEADER: &str = "ANGLE (";
    if renderer_string.starts_with(HEADER) && renderer_string.ends_with(')') {
        let inner = &renderer_string[HEADER.len()..renderer_string.len() - 1];
        if renderer_string.contains("Direct3D11") {
            return (GrGLAngleBackend::D3D11, inner);
        } else if renderer_string.contains("Direct3D9") {
            return (GrGLAngleBackend::D3D9, inner);
        } else if renderer_string.contains("Metal") {
            return (GrGLAngleBackend::Metal, inner);
        } else if renderer_string.contains("OpenGL") {
            return (GrGLAngleBackend::OpenGL, inner);
        } else if renderer_string.contains("Vulkan") {
            return (GrGLAngleBackend::Vulkan, inner);
        }
    }
    (GrGLAngleBackend::Unknown, "")
}

/// Mirrors `get_angle_gl_vendor_and_renderer` in `GrGLUtil.cpp`.
pub fn gl_get_angle_gl_vendor_and_renderer(
    inner_string: &str,
    has_nv_path_rendering: bool,
) -> (GrGLVendor, GrGLRenderer, GrGLDriver, GrGLDriverVersion) {
    let parts: Vec<&str> = inner_string
        .split(',')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 {
        return (
            GrGLVendor::Other,
            GrGLRenderer::Other,
            GrGLDriver::Unknown,
            GR_GL_DRIVER_UNKNOWN_VER,
        );
    }
    let angle_vendor_str = parts[0];
    let angle_renderer_str = if parts[1].len() > 1 {
        &parts[1][1..]
    } else {
        ""
    };
    let angle_version_str = if parts[2].len() > 1 {
        &parts[2][1..]
    } else {
        ""
    };

    let angle_vendor = gl_get_vendor(angle_vendor_str);
    let (angle_driver, angle_driver_version) = gl_get_driver_and_version(
        GrGLStandard::Gles,
        angle_vendor,
        angle_vendor_str,
        angle_renderer_str,
        angle_version_str,
    );
    let angle_renderer = gl_get_renderer(angle_renderer_str, has_nv_path_rendering);
    (
        angle_vendor,
        angle_renderer,
        angle_driver,
        angle_driver_version,
    )
}

/// Mirrors `get_angle_metal_vendor` in `GrGLUtil.cpp`.
pub fn gl_get_angle_metal_vendor(inner_string: &str) -> GrGLVendor {
    if inner_string.contains("Intel") {
        GrGLVendor::Intel
    } else {
        GrGLVendor::Other
    }
}

/// Mirrors `get_angle_vulkan_vendor` in `GrGLUtil.cpp`.
pub fn gl_get_angle_vulkan_vendor(inner_string: &str) -> GrGLVendor {
    if inner_string.contains("ARM") {
        GrGLVendor::Arm
    } else if inner_string.contains("Imagination") {
        GrGLVendor::Imagination
    } else {
        GrGLVendor::Other
    }
}

/// Mirrors `get_angle_d3d_vendor_and_renderer` in `GrGLUtil.cpp`.
pub fn gl_get_angle_d3d_vendor_and_renderer(
    inner_string: &str,
) -> (GrGLVendor, GrGLRenderer, GrGLDriver, GrGLDriverVersion) {
    let mut vendor = GrGLVendor::Other;
    let mut renderer = GrGLRenderer::Other;

    if inner_string.contains("Intel") {
        vendor = GrGLVendor::Intel;
        if let Some(idx) = inner_string.find("HD Graphics") {
            let model_str = &inner_string[idx..];
            let model_number = {
                let mut s = Scanner::new(model_str);
                if s.lit("HD Graphics ") {
                    s.int_i()
                } else {
                    None
                }
            }
            .or_else(|| {
                let mut s = Scanner::new(model_str);
                if s.lit("HD Graphics P") {
                    s.int_i()
                } else {
                    None
                }
            });
            if let Some(num) = model_number {
                match num {
                    2000 | 3000 | 4000 | 2500 => renderer = GrGLRenderer::IntelSandyBridge,
                    510 | 515 | 520 | 530 => renderer = GrGLRenderer::IntelSkyLake,
                    _ => {}
                }
            }
        } else if let Some(idx) = inner_string.find("Iris") {
            let model_str = &inner_string[idx..];
            let model_number = {
                let mut s = Scanner::new(model_str);
                if s.lit("Iris(TM) Graphics ") {
                    s.int_i()
                } else {
                    None
                }
            }
            .or_else(|| {
                let mut s = Scanner::new(model_str);
                if s.lit("Iris(TM) Pro Graphics ") {
                    s.int_i()
                } else {
                    None
                }
            })
            .or_else(|| {
                let mut s = Scanner::new(model_str);
                if s.lit("Iris(TM) Pro Graphics P") {
                    s.int_i()
                } else {
                    None
                }
            });
            if let Some(num) = model_number {
                match num {
                    540 | 550 | 555 | 580 => renderer = GrGLRenderer::IntelSkyLake,
                    _ => {}
                }
            }
        }
    } else if inner_string.contains("NVIDIA") {
        vendor = GrGLVendor::Nvidia;
    } else if inner_string.contains("Radeon") {
        vendor = GrGLVendor::Ati;
    }

    (
        vendor,
        renderer,
        GrGLDriver::Unknown,
        GR_GL_DRIVER_UNKNOWN_VER,
    )
}

/// Mirrors `get_webgl_vendor_and_renderer` in `GrGLUtil.cpp`.
pub fn gl_get_webgl_vendor_and_renderer(
    has_debug_renderer_info: bool,
    webgl_vendor_string: &str,
    webgl_renderer_string: &str,
    has_nv_path_rendering: bool,
) -> (GrGLVendor, GrGLRenderer) {
    if !has_debug_renderer_info {
        return (GrGLVendor::Other, GrGLRenderer::Other);
    }
    let mut webgl_vendor = gl_get_vendor(webgl_vendor_string);
    let webgl_renderer = gl_get_renderer(webgl_renderer_string, has_nv_path_rendering);
    if webgl_vendor == GrGLVendor::Other && webgl_renderer_string.contains("Intel") {
        webgl_vendor = GrGLVendor::Intel;
    }
    (webgl_vendor, webgl_renderer)
}

/// Mirrors `GrGLDriverInfo` in `src/gpu/ganesh/gl/GrGLUtil.h`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GrGLDriverInfo {
    pub standard: GrGLStandard,
    pub version: GrGLVersion,
    pub glsl_version: GrGLSLVersion,
    pub vendor: GrGLVendor,
    pub renderer: GrGLRenderer,
    pub driver: GrGLDriver,
    pub driver_version: GrGLDriverVersion,

    pub angle_backend: GrGLAngleBackend,
    pub angle_vendor: GrGLVendor,
    pub angle_renderer: GrGLRenderer,
    pub angle_driver: GrGLDriver,
    pub angle_driver_version: GrGLDriverVersion,

    pub webgl_vendor: GrGLVendor,
    pub webgl_renderer: GrGLRenderer,

    pub is_over_command_buffer: bool,
    pub is_running_over_virgl: bool,
}

impl Default for GrGLDriverInfo {
    fn default() -> Self {
        Self {
            standard: GrGLStandard::None,
            version: GR_GL_INVALID_VER,
            glsl_version: GR_GLSL_INVALID_VER,
            vendor: GrGLVendor::Other,
            renderer: GrGLRenderer::Other,
            driver: GrGLDriver::Unknown,
            driver_version: GR_GL_DRIVER_UNKNOWN_VER,
            angle_backend: GrGLAngleBackend::Unknown,
            angle_vendor: GrGLVendor::Other,
            angle_renderer: GrGLRenderer::Other,
            angle_driver: GrGLDriver::Unknown,
            angle_driver_version: GR_GL_DRIVER_UNKNOWN_VER,
            webgl_vendor: GrGLVendor::Other,
            webgl_renderer: GrGLRenderer::Other,
            is_over_command_buffer: false,
            is_running_over_virgl: false,
        }
    }
}

/// Mirrors `GrGLGetDriverInfo` in `GrGLUtil.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn gl_get_driver_info(
    standard: GrGLStandard,
    version_str: &str,
    sl_version_str: &str,
    renderer_str: &str,
    vendor_str: &str,
    has_nv_path_rendering: bool,
    has_webgl_debug_renderer_info: bool,
    webgl_vendor_str: &str,
    webgl_renderer_str: &str,
    is_android: bool,
) -> GrGLDriverInfo {
    let mut info = GrGLDriverInfo {
        standard,
        ..Default::default()
    };
    info.version = gl_get_version_from_string(version_str);
    info.glsl_version = gl_get_glsl_version_from_string(sl_version_str, is_android);
    info.vendor = gl_get_vendor(vendor_str);
    info.renderer = gl_get_renderer(renderer_str, has_nv_path_rendering);

    let (driver, driver_version) =
        gl_get_driver_and_version(standard, info.vendor, vendor_str, renderer_str, version_str);
    info.driver = driver;
    info.driver_version = driver_version;

    let (angle_backend, inner) = gl_get_angle_backend(renderer_str);
    info.angle_backend = angle_backend;

    match angle_backend {
        GrGLAngleBackend::D3D9 | GrGLAngleBackend::D3D11 => {
            let (av, ar, ad, adv) = gl_get_angle_d3d_vendor_and_renderer(inner);
            info.angle_vendor = av;
            info.angle_renderer = ar;
            info.angle_driver = ad;
            info.angle_driver_version = adv;
        }
        GrGLAngleBackend::OpenGL => {
            let (av, ar, ad, adv) =
                gl_get_angle_gl_vendor_and_renderer(inner, has_nv_path_rendering);
            info.angle_vendor = av;
            info.angle_renderer = ar;
            info.angle_driver = ad;
            info.angle_driver_version = adv;
        }
        GrGLAngleBackend::Metal => {
            info.angle_vendor = gl_get_angle_metal_vendor(inner);
        }
        GrGLAngleBackend::Vulkan => {
            info.angle_vendor = gl_get_angle_vulkan_vendor(inner);
        }
        GrGLAngleBackend::Unknown => {}
    }

    if info.renderer == GrGLRenderer::WebGl {
        let (wv, wr) = gl_get_webgl_vendor_and_renderer(
            has_webgl_debug_renderer_info,
            webgl_vendor_str,
            webgl_renderer_str,
            has_nv_path_rendering,
        );
        info.webgl_vendor = wv;
        info.webgl_renderer = wr;
    }

    info.is_over_command_buffer = gl_is_command_buffer(renderer_str, version_str);
    info.is_running_over_virgl = gl_is_virgl(renderer_str);

    info
}

// ============================================================================
// GLSL Generation (GrGLGLSL.cpp)
// ============================================================================

/// Mirrors `GrGLGetGLSLGeneration` in `src/gpu/ganesh/gl/GrGLGLSL.cpp`.
pub fn gl_get_glsl_generation(info: &GrGLDriverInfo) -> Option<GlslGeneration> {
    let gl_major = gl_major_ver(info.version);
    let gl_minor = gl_minor_ver(info.version);
    let ver = info
        .glsl_version
        .min(glsl_ver(gl_major, 10u32.saturating_mul(gl_minor)));
    if info.glsl_version == GR_GLSL_INVALID_VER {
        return None;
    }

    match info.standard {
        GrGLStandard::Gl => {
            let gen = if ver >= glsl_ver(4, 20) {
                GlslGeneration::G420
            } else if ver >= glsl_ver(4, 00) {
                GlslGeneration::G400
            } else if ver >= glsl_ver(3, 30) {
                GlslGeneration::G330
            } else if ver >= glsl_ver(1, 50) {
                GlslGeneration::G150
            } else if ver >= glsl_ver(1, 40) {
                GlslGeneration::G140
            } else if ver >= glsl_ver(1, 30) {
                GlslGeneration::G130
            } else {
                GlslGeneration::G110
            };
            Some(gen)
        }
        GrGLStandard::Gles => {
            let gen = if ver >= glsl_ver(3, 20) {
                GlslGeneration::G320Es
            } else if ver >= glsl_ver(3, 10) {
                GlslGeneration::G310Es
            } else if ver >= glsl_ver(3, 00) {
                GlslGeneration::G300ES
            } else {
                GlslGeneration::G100ES
            };
            Some(gen)
        }
        GrGLStandard::WebGl => {
            let gen = if ver >= glsl_ver(2, 0) {
                GlslGeneration::G300ES
            } else {
                GlslGeneration::G100ES
            };
            Some(gen)
        }
        GrGLStandard::None => None,
    }
}

// ============================================================================
// Stencil & Format Helpers (GrGLUtil.cpp / GrGLUtil.h)
// ============================================================================

/// Mirrors `GrToGLStencilFunc` in `GrGLUtil.cpp`.
pub const fn gl_to_stencil_func(test: u16) -> u32 {
    const TABLE: [u32; 8] = [
        GR_GL_ALWAYS,   // 0: kAlways
        GR_GL_NEVER,    // 1: kNever
        GR_GL_GREATER,  // 2: kGreater
        GR_GL_GEQUAL,   // 3: kGEqual
        GR_GL_LESS,     // 4: kLess
        GR_GL_LEQUAL,   // 5: kLEqual
        GR_GL_EQUAL,    // 6: kEqual
        GR_GL_NOTEQUAL, // 7: kNotEqual
    ];
    if (test as usize) < TABLE.len() {
        TABLE[test as usize]
    } else {
        GR_GL_ALWAYS
    }
}

/// Mirrors `GrGLFormatIsCompressed` in `GrGLUtil.cpp`.
#[inline]
pub const fn gl_format_is_compressed(format: GrGLFormat) -> bool {
    matches!(
        format,
        GrGLFormat::CompressedEtc1Rgb8
            | GrGLFormat::CompressedRgb8Etc2
            | GrGLFormat::CompressedRgb8Bc1
            | GrGLFormat::CompressedRgba8Bc1
    )
}

/// Mirrors `GrGLFormatFromGLEnum` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_from_enum(gl_format: u32) -> GrGLFormat {
    match gl_format {
        GR_GL_RGBA8 => GrGLFormat::Rgba8,
        GR_GL_R8 => GrGLFormat::R8,
        GR_GL_ALPHA8 => GrGLFormat::Alpha8,
        GR_GL_LUMINANCE8 => GrGLFormat::Luminance8,
        GR_GL_LUMINANCE8_ALPHA8 => GrGLFormat::Luminance8Alpha8,
        GR_GL_BGRA8 => GrGLFormat::Bgra8,
        GR_GL_RGB565 => GrGLFormat::Rgb565,
        GR_GL_RGBA16F => GrGLFormat::Rgba16F,
        GR_GL_LUMINANCE16F => GrGLFormat::Luminance16F,
        GR_GL_R16F => GrGLFormat::R16F,
        GR_GL_RGB8 => GrGLFormat::Rgb8,
        GR_GL_RGBX8 => GrGLFormat::Rgbx8,
        GR_GL_RG8 => GrGLFormat::Rg8,
        GR_GL_RGB10_A2 => GrGLFormat::Rgb10A2,
        GR_GL_RGBA4 => GrGLFormat::Rgba4,
        GR_GL_SRGB8_ALPHA8 => GrGLFormat::Srgb8Alpha8,
        GR_GL_COMPRESSED_ETC1_RGB8 => GrGLFormat::CompressedEtc1Rgb8,
        GR_GL_COMPRESSED_RGB8_ETC2 => GrGLFormat::CompressedRgb8Etc2,
        GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT => GrGLFormat::CompressedRgb8Bc1,
        GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT => GrGLFormat::CompressedRgba8Bc1,
        GR_GL_R16 => GrGLFormat::R16,
        GR_GL_RG16 => GrGLFormat::Rg16,
        GR_GL_RGBA16 => GrGLFormat::Rgba16,
        GR_GL_RG16F => GrGLFormat::Rg16F,
        GR_GL_STENCIL_INDEX8 => GrGLFormat::StencilIndex8,
        GR_GL_STENCIL_INDEX16 => GrGLFormat::StencilIndex16,
        GR_GL_DEPTH24_STENCIL8 => GrGLFormat::Depth24Stencil8,
        _ => GrGLFormat::Unknown,
    }
}

/// Mirrors `GrGLFormatToEnum` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_to_enum(format: GrGLFormat) -> u32 {
    match format {
        GrGLFormat::Rgba8 => GR_GL_RGBA8,
        GrGLFormat::R8 => GR_GL_R8,
        GrGLFormat::Alpha8 => GR_GL_ALPHA8,
        GrGLFormat::Luminance8 => GR_GL_LUMINANCE8,
        GrGLFormat::Luminance8Alpha8 => GR_GL_LUMINANCE8_ALPHA8,
        GrGLFormat::Bgra8 => GR_GL_BGRA8,
        GrGLFormat::Rgb565 => GR_GL_RGB565,
        GrGLFormat::Rgba16F => GR_GL_RGBA16F,
        GrGLFormat::Luminance16F => GR_GL_LUMINANCE16F,
        GrGLFormat::R16F => GR_GL_R16F,
        GrGLFormat::Rgb8 => GR_GL_RGB8,
        GrGLFormat::Rgbx8 => GR_GL_RGBX8,
        GrGLFormat::Rg8 => GR_GL_RG8,
        GrGLFormat::Rgb10A2 => GR_GL_RGB10_A2,
        GrGLFormat::Rgba4 => GR_GL_RGBA4,
        GrGLFormat::Srgb8Alpha8 => GR_GL_SRGB8_ALPHA8,
        GrGLFormat::CompressedEtc1Rgb8 => GR_GL_COMPRESSED_ETC1_RGB8,
        GrGLFormat::CompressedRgb8Etc2 => GR_GL_COMPRESSED_RGB8_ETC2,
        GrGLFormat::CompressedRgb8Bc1 => GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT,
        GrGLFormat::CompressedRgba8Bc1 => GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT,
        GrGLFormat::R16 => GR_GL_R16,
        GrGLFormat::Rg16 => GR_GL_RG16,
        GrGLFormat::Rgba16 => GR_GL_RGBA16,
        GrGLFormat::Rg16F => GR_GL_RG16F,
        GrGLFormat::StencilIndex8 => GR_GL_STENCIL_INDEX8,
        GrGLFormat::StencilIndex16 => GR_GL_STENCIL_INDEX16,
        GrGLFormat::Depth24Stencil8 => GR_GL_DEPTH24_STENCIL8,
        GrGLFormat::Unknown => 0,
    }
}

/// Mirrors `GrGLFormatBytesPerBlock` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_bytes_per_block(format: GrGLFormat) -> usize {
    match format {
        GrGLFormat::Rgba8 => 4,
        GrGLFormat::R8 => 1,
        GrGLFormat::Alpha8 => 1,
        GrGLFormat::Luminance8 => 1,
        GrGLFormat::Luminance8Alpha8 => 2,
        GrGLFormat::Bgra8 => 4,
        GrGLFormat::Rgb565 => 2,
        GrGLFormat::Rgba16F => 8,
        GrGLFormat::Luminance16F => 2,
        GrGLFormat::R16F => 2,
        GrGLFormat::Rgb8 => 4,
        GrGLFormat::Rgbx8 => 4,
        GrGLFormat::Rg8 => 2,
        GrGLFormat::Rgb10A2 => 4,
        GrGLFormat::Rgba4 => 2,
        GrGLFormat::Srgb8Alpha8 => 4,
        GrGLFormat::CompressedEtc1Rgb8 => 8,
        GrGLFormat::CompressedRgb8Etc2 => 8,
        GrGLFormat::CompressedRgb8Bc1 => 8,
        GrGLFormat::CompressedRgba8Bc1 => 8,
        GrGLFormat::R16 => 2,
        GrGLFormat::Rg16 => 4,
        GrGLFormat::Rgba16 => 8,
        GrGLFormat::Rg16F => 4,
        GrGLFormat::StencilIndex8 => 1,
        GrGLFormat::StencilIndex16 => 2,
        GrGLFormat::Depth24Stencil8 => 4,
        GrGLFormat::Unknown => 0,
    }
}

/// Mirrors `GrGLFormatStencilBits` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_stencil_bits(format: GrGLFormat) -> i32 {
    match format {
        GrGLFormat::StencilIndex8 | GrGLFormat::Depth24Stencil8 => 8,
        GrGLFormat::StencilIndex16 => 16,
        _ => 0,
    }
}

/// Mirrors `GrGLFormatChannels` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_channels(format: GrGLFormat) -> u32 {
    match format {
        GrGLFormat::Rgba8
        | GrGLFormat::Bgra8
        | GrGLFormat::Rgba16F
        | GrGLFormat::Rgb10A2
        | GrGLFormat::Rgba4
        | GrGLFormat::Srgb8Alpha8
        | GrGLFormat::CompressedRgba8Bc1
        | GrGLFormat::Rgba16 => RGBA_CHANNEL_FLAGS,
        GrGLFormat::R8 | GrGLFormat::R16F | GrGLFormat::R16 => RED_CHANNEL_FLAG,
        GrGLFormat::Alpha8 => ALPHA_CHANNEL_FLAG,
        GrGLFormat::Luminance8 | GrGLFormat::Luminance16F => GRAY_CHANNEL_FLAG,
        GrGLFormat::Luminance8Alpha8 => GRAY_ALPHA_CHANNEL_FLAGS,
        GrGLFormat::Rgb565
        | GrGLFormat::Rgb8
        | GrGLFormat::Rgbx8
        | GrGLFormat::CompressedEtc1Rgb8
        | GrGLFormat::CompressedRgb8Etc2
        | GrGLFormat::CompressedRgb8Bc1 => RGB_CHANNEL_FLAGS,
        GrGLFormat::Rg8 | GrGLFormat::Rg16 | GrGLFormat::Rg16F => RG_CHANNEL_FLAGS,
        GrGLFormat::Unknown
        | GrGLFormat::StencilIndex8
        | GrGLFormat::StencilIndex16
        | GrGLFormat::Depth24Stencil8 => 0,
    }
}

/// Mirrors `GrGLFormatIsSRGB` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_is_srgb(format: GrGLFormat) -> bool {
    matches!(format, GrGLFormat::Srgb8Alpha8)
}

/// Mirrors `GrGLFormatIsPackedDepthStencil` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_is_packed_depth_stencil(format: GrGLFormat) -> bool {
    matches!(format, GrGLFormat::Depth24Stencil8)
}

/// Mirrors `GrGLFormatToStr` in `GrGLUtil.h`.
#[inline]
pub const fn gl_format_to_str(gl_format: u32) -> &'static str {
    match gl_format {
        GR_GL_RGBA8 => "RGBA8",
        GR_GL_R8 => "R8",
        GR_GL_ALPHA8 => "ALPHA8",
        GR_GL_LUMINANCE8 => "LUMINANCE8",
        GR_GL_LUMINANCE8_ALPHA8 => "LUMINANCE8_ALPHA8",
        GR_GL_BGRA8 => "BGRA8",
        GR_GL_RGB565 => "RGB565",
        GR_GL_RGBA16F => "RGBA16F",
        GR_GL_LUMINANCE16F => "LUMINANCE16F",
        GR_GL_R16F => "R16F",
        GR_GL_RGB8 => "RGB8",
        GR_GL_RG8 => "RG8",
        GR_GL_RGB10_A2 => "RGB10_A2",
        GR_GL_RGBA4 => "RGBA4",
        GR_GL_RGBA32F => "RGBA32F",
        GR_GL_SRGB8_ALPHA8 => "SRGB8_ALPHA8",
        GR_GL_COMPRESSED_ETC1_RGB8 => "ETC1",
        GR_GL_COMPRESSED_RGB8_ETC2 => "ETC2",
        GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT => "RGB8_BC1",
        GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT => "RGBA8_BC1",
        GR_GL_R16 => "R16",
        GR_GL_RG16 => "RG16",
        GR_GL_RGBA16 => "RGBA16",
        GR_GL_RG16F => "RG16F",
        GR_GL_STENCIL_INDEX8 => "STENCIL_INDEX8",
        GR_GL_STENCIL_INDEX16 => "STENCIL_INDEX16",
        GR_GL_DEPTH24_STENCIL8 => "DEPTH24_STENCIL8",
        _ => "Unknown",
    }
}

// ============================================================================
// GrGLTypesPriv.cpp: TextureParameters & SurfaceInfo
// ============================================================================

/// Mirrors `GrGLTextureParameters::SamplerOverriddenState`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct SamplerOverriddenState {
    pub min_filter: u32,
    pub mag_filter: u32,
    pub wrap_s: u32,
    pub wrap_t: u32,
    pub min_lod: f32,
    pub max_lod: f32,
    pub max_aniso: f32,
    pub border_color_invalid: bool,
}

impl Default for SamplerOverriddenState {
    fn default() -> Self {
        Self::new_default()
    }
}

impl SamplerOverriddenState {
    /// OpenGL default texture sampler state (`SamplerOverriddenState::SamplerOverriddenState()`).
    pub const fn new_default() -> Self {
        Self {
            min_filter: GR_GL_NEAREST_MIPMAP_LINEAR,
            mag_filter: GR_GL_LINEAR,
            wrap_s: GR_GL_REPEAT,
            wrap_t: GR_GL_REPEAT,
            min_lod: -1000.0,
            max_lod: 1000.0,
            max_aniso: 1.0,
            border_color_invalid: false,
        }
    }

    /// Mirrors `SamplerOverriddenState::invalidate()`.
    pub const fn invalidated() -> Self {
        Self {
            min_filter: !0u32,
            mag_filter: !0u32,
            wrap_s: !0u32,
            wrap_t: !0u32,
            min_lod: f32::NAN,
            max_lod: f32::NAN,
            max_aniso: -1.0,
            border_color_invalid: true,
        }
    }

    pub fn invalidate(&mut self) {
        *self = Self::invalidated();
    }
}

/// Mirrors `GrGLTextureParameters::NonsamplerState`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NonsamplerState {
    pub base_mipmap_level: i32,
    pub max_mipmap_level: i32,
    pub swizzle_is_rgba: bool,
}

impl Default for NonsamplerState {
    fn default() -> Self {
        Self::new_default()
    }
}

impl NonsamplerState {
    /// OpenGL default non-sampler state (`NonsamplerState::NonsamplerState()`).
    pub const fn new_default() -> Self {
        Self {
            base_mipmap_level: 0,
            max_mipmap_level: 1000,
            swizzle_is_rgba: true,
        }
    }

    /// Mirrors `NonsamplerState::invalidate()`.
    pub const fn invalidated() -> Self {
        Self {
            base_mipmap_level: !0i32,
            max_mipmap_level: !0i32,
            swizzle_is_rgba: false,
        }
    }

    pub fn invalidate(&mut self) {
        *self = Self::invalidated();
    }
}

/// Mirrors `GrGLTextureSpec`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlTextureSpecFields {
    pub target: u32,
    pub format: u32,
}

/// Mirrors `GrGLSurfaceInfo`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlSurfaceInfoFields {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub target: u32,
    pub format: u32,
}

/// Mirrors `GrGLTextureSpecToSurfaceInfo`.
#[inline]
pub const fn gl_texture_spec_to_surface_info(
    spec: GlTextureSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> GlSurfaceInfoFields {
    GlSurfaceInfoFields {
        sample_count,
        level_count,
        is_protected,
        target: spec.target,
        format: spec.format,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_standard_and_version_parsing() {
        assert_eq!(gl_get_standard_in_use_from_string("4.6.0 NVIDIA 535.129"), GrGLStandard::Gl);
        assert_eq!(gl_get_version_from_string("4.6.0 NVIDIA 535.129"), gl_ver(4, 6));

        assert_eq!(
            gl_get_standard_in_use_from_string("4.6 (Core Profile) Mesa 23.2.1"),
            GrGLStandard::Gl
        );
        assert_eq!(
            gl_get_version_from_string("4.6 Mesa 23.2.1"),
            gl_ver(4, 6)
        );

        assert_eq!(
            gl_get_standard_in_use_from_string("OpenGL ES 3.2 v1.r26p0-01rel0"),
            GrGLStandard::Gles
        );
        assert_eq!(
            gl_get_version_from_string("OpenGL ES 3.2 v1.r26p0-01rel0"),
            gl_ver(3, 2)
        );

        assert_eq!(
            gl_get_standard_in_use_from_string("OpenGL ES-CM 1.1"),
            GrGLStandard::None
        );
        assert_eq!(
            gl_get_version_from_string("OpenGL ES-CM 1.1"),
            gl_ver(1, 1)
        );

        let webgl = "OpenGL ES 2.0 (WebGL 2.0 (OpenGL ES 3.0 Chromium))";
        assert_eq!(gl_get_standard_in_use_from_string(webgl), GrGLStandard::WebGl);
        assert_eq!(gl_get_version_from_string(webgl), gl_ver(2, 0));
    }

    #[test]
    fn test_glsl_version_and_generation() {
        assert_eq!(gl_get_glsl_version_from_string("4.60 NVIDIA", false), glsl_ver(4, 60));
        assert_eq!(
            gl_get_glsl_version_from_string("OpenGL ES GLSL ES 3.20", false),
            glsl_ver(3, 20)
        );
        assert_eq!(
            gl_get_glsl_version_from_string("OpenGL ES GLSL 3.00", false),
            GR_GLSL_INVALID_VER
        );
        assert_eq!(
            gl_get_glsl_version_from_string("OpenGL ES GLSL 3.00", true),
            glsl_ver(3, 0)
        );

        // Adreno 308 clamping bug: GL 3.0 with GLSL 3.10 -> pinned to 3.00 (k300es)
        let mut info = GrGLDriverInfo::default();
        info.standard = GrGLStandard::Gles;
        info.version = gl_ver(3, 0);
        info.glsl_version = glsl_ver(3, 10);
        assert_eq!(gl_get_glsl_generation(&info), Some(GlslGeneration::G300ES));

        info.standard = GrGLStandard::Gl;
        info.version = gl_ver(4, 5);
        info.glsl_version = glsl_ver(4, 50);
        assert_eq!(gl_get_glsl_generation(&info), Some(GlslGeneration::G420));

        info.standard = GrGLStandard::WebGl;
        info.version = gl_ver(2, 0);
        info.glsl_version = glsl_ver(3, 00);
        assert_eq!(gl_get_glsl_generation(&info), Some(GlslGeneration::G300ES));
    }

    #[test]
    fn test_vendor_renderer_driver_angle() {
        assert_eq!(gl_get_vendor("Intel Inc."), GrGLVendor::Intel);
        assert_eq!(gl_get_vendor("Qualcomm"), GrGLVendor::Qualcomm);
        assert_eq!(gl_get_vendor("freedreno"), GrGLVendor::Qualcomm);

        assert_eq!(gl_get_renderer("Adreno (TM) 640", false), GrGLRenderer::Adreno640);
        assert_eq!(gl_get_renderer("FD630", false), GrGLRenderer::Adreno630);
        assert_eq!(
            gl_get_renderer("Intel(R) UHD Graphics 630", false),
            GrGLRenderer::IntelCoffeeLake
        );
        assert_eq!(
            gl_get_renderer("Intel(R) HD Graphics 630", false),
            GrGLRenderer::IntelKabyLake
        );
        assert_eq!(
            gl_get_renderer("AMD Radeon (TM) Pro 5500M", false),
            GrGLRenderer::AmdRadeonPro5xxx
        );
        assert_eq!(gl_get_renderer("Mali-G78", false), GrGLRenderer::MaliG);
        assert_eq!(gl_get_renderer("Mali-450 MP", false), GrGLRenderer::Mali4xx);
        assert_eq!(gl_get_renderer("llvmpipe (LLVM 15)", false), GrGLRenderer::GalliumLlvm);

        let info = gl_get_driver_info(
            GrGLStandard::Gles,
            "OpenGL ES 3.0 (ANGLE 2.1.0)",
            "OpenGL ES GLSL ES 3.00",
            "ANGLE (Intel, Intel(R) HD Graphics 530 Direct3D11 vs_5_0 ps_5_0)",
            "Google Inc.",
            false,
            false,
            "",
            "",
            false,
        );
        assert_eq!(info.angle_backend, GrGLAngleBackend::D3D11);
        assert_eq!(info.angle_vendor, GrGLVendor::Intel);
        assert_eq!(info.angle_renderer, GrGLRenderer::IntelSkyLake);

        let arm_info = gl_get_driver_info(
            GrGLStandard::Gles,
            "OpenGL ES 3.2 v1.r26p0-01rel0.217d",
            "OpenGL ES GLSL ES 3.20",
            "Mali-G76",
            "ARM",
            false,
            false,
            "",
            "",
            false,
        );
        assert_eq!(arm_info.driver, GrGLDriver::Arm);
        assert_eq!(arm_info.driver_version, gl_driver_ver(1, 26, 0));

        assert!(gl_is_command_buffer("Chromium", "OpenGL ES 3.0"));
        assert!(gl_is_command_buffer("Other", "OpenGL ES 3.0 Chromium"));
        assert!(!gl_is_command_buffer("Other", "OpenGL ES 3.0 Mesa 23.0"));
        assert!(gl_is_virgl("virgl (Mesa)"));
    }

    #[test]
    fn test_texture_parameters_and_formats() {
        let mut s = SamplerOverriddenState::new_default();
        assert_eq!(s.min_filter, GR_GL_NEAREST_MIPMAP_LINEAR);
        assert_eq!(s.mag_filter, GR_GL_LINEAR);
        assert!(!s.border_color_invalid);
        s.invalidate();
        assert_eq!(s.min_filter, !0u32);
        assert!(s.min_lod.is_nan());
        assert!(s.max_lod.is_nan());
        assert_eq!(s.max_aniso, -1.0);
        assert!(s.border_color_invalid);

        let mut ns = NonsamplerState::new_default();
        assert_eq!(ns.base_mipmap_level, 0);
        assert_eq!(ns.max_mipmap_level, 1000);
        assert!(ns.swizzle_is_rgba);
        ns.invalidate();
        assert_eq!(ns.base_mipmap_level, -1);
        assert_eq!(ns.max_mipmap_level, -1);
        assert!(!ns.swizzle_is_rgba);

        assert!(gl_format_is_compressed(GrGLFormat::CompressedRgb8Etc2));
        assert!(!gl_format_is_compressed(GrGLFormat::Rgba8));
        assert_eq!(gl_to_stencil_func(0), GR_GL_ALWAYS);
        assert_eq!(gl_to_stencil_func(7), GR_GL_NOTEQUAL);
    }
}
