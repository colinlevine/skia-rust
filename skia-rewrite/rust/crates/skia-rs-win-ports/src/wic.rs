//! Windows Imaging Component (WIC) pixel format GUID table, alpha type recommendation,
//! EXIF orientation validation, and output format selection.
//!
//! Ports logic from `src/ports/SkImageGeneratorWIC.cpp`.

/// Portable representation of Win32 `GUID` / `WICPixelFormatGUID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WicGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl WicGuid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

/// Exact `GUID_WICPixelFormat*` definitions from Windows SDK `wincodec.h`.
pub mod guids {
    use super::WicGuid;

    const fn std_pf(b7: u8) -> WicGuid {
        WicGuid::new(
            0x6fddc324,
            0x4e03,
            0x4bfe,
            [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, b7],
        )
    }

    pub const BLACK_WHITE: WicGuid = std_pf(0x05);
    pub const GRAY_2BPP: WicGuid = std_pf(0x06);
    pub const GRAY_4BPP: WicGuid = std_pf(0x07);
    pub const GRAY_8BPP: WicGuid = std_pf(0x08);
    pub const BGR555_16BPP: WicGuid = std_pf(0x09);
    pub const BGR565_16BPP: WicGuid = std_pf(0x0a);
    pub const GRAY_16BPP: WicGuid = std_pf(0x0b);
    pub const BGR_24BPP: WicGuid = std_pf(0x0c);
    pub const RGB_24BPP: WicGuid = std_pf(0x0d);
    pub const BGR_32BPP: WicGuid = std_pf(0x0e);
    pub const BGRA_32BPP: WicGuid = std_pf(0x0f);
    pub const PBGRA_32BPP: WicGuid = std_pf(0x10);
    pub const GRAY_32BPP_FLOAT: WicGuid = std_pf(0x11);
    pub const RGB_48BPP_FIXED_POINT: WicGuid = std_pf(0x12);
    pub const GRAY_16BPP_FIXED_POINT: WicGuid = std_pf(0x13);
    pub const BGR101010_32BPP: WicGuid = std_pf(0x14);
    pub const RGB_48BPP: WicGuid = std_pf(0x15);
    pub const RGB_96BPP_FIXED_POINT: WicGuid = std_pf(0x18);
    pub const RGB_128BPP_FLOAT: WicGuid = std_pf(0x1b);
    pub const CMYK_32BPP: WicGuid = std_pf(0x1c);
    pub const CMYK_64BPP: WicGuid = std_pf(0x1f);
    pub const RGB_48BPP_HALF: WicGuid = std_pf(0x3b);
    pub const RGBE_32BPP: WicGuid = std_pf(0x3d);
    pub const GRAY_16BPP_HALF: WicGuid = std_pf(0x3e);
    pub const GRAY_32BPP_FIXED_POINT: WicGuid = std_pf(0x3f);
    pub const RGB_64BPP_FIXED_POINT: WicGuid = std_pf(0x40);
    pub const RGB_128BPP_FIXED_POINT: WicGuid = std_pf(0x41);
    pub const RGB_64BPP_HALF: WicGuid = std_pf(0x42);

    // Non-standard-prefix GUIDs from Windows SDK wincodec.h:
    pub const BGR_48BPP: WicGuid = WicGuid::new(
        0xe605a384,
        0xb468,
        0x46ce,
        [0xbb, 0x2e, 0x36, 0xf1, 0x80, 0xe6, 0x43, 0x13],
    );
    pub const BGR_48BPP_FIXED_POINT: WicGuid = WicGuid::new(
        0x49ca140e,
        0xcab6,
        0x493b,
        [0x9d, 0xdf, 0x60, 0x18, 0x7c, 0x37, 0x53, 0x2a],
    );
    pub const RGB_32BPP: WicGuid = WicGuid::new(
        0xd98c6b95,
        0x3efe,
        0x47d6,
        [0xbb, 0x25, 0xeb, 0x17, 0x48, 0xab, 0x0c, 0xf1],
    );
    pub const RGB_64BPP: WicGuid = WicGuid::new(
        0xa1182111,
        0x186d,
        0x4d42,
        [0xbc, 0x6a, 0x9c, 0x83, 0x03, 0xa8, 0xdf, 0xf9],
    );
    pub const RGB_96BPP_FLOAT: WicGuid = WicGuid::new(
        0xe3fed78f,
        0xe8db,
        0x4acf,
        [0x84, 0xc1, 0xe9, 0x7f, 0x61, 0x36, 0xb3, 0x27],
    );
    pub const Y_8BPP: WicGuid = WicGuid::new(
        0x91b4db54,
        0x2df9,
        0x42f0,
        [0xb4, 0x49, 0x29, 0x09, 0xbb, 0x3d, 0xf8, 0x8e],
    );
    pub const CB_8BPP: WicGuid = WicGuid::new(
        0x1339f224,
        0x6bfe,
        0x4c3e,
        [0x93, 0x02, 0xe4, 0xf3, 0xa6, 0xd0, 0xca, 0x2a],
    );
    pub const CR_8BPP: WicGuid = WicGuid::new(
        0xb8145053,
        0x2116,
        0x49f0,
        [0x88, 0x35, 0xed, 0x84, 0x4b, 0x20, 0x5c, 0x51],
    );
    pub const CBCR_16BPP: WicGuid = WicGuid::new(
        0xff95ba6e,
        0x11e0,
        0x4263,
        [0xbb, 0x45, 0x01, 0x72, 0x1f, 0x34, 0x60, 0xa4],
    );
}

/// Complete list of the 35 opaque `GUID_WICPixelFormat*` values checked by
/// `SkImageGeneratorWIC::MakeFromEncodedWIC`.
pub const ALL_OPAQUE_GUIDS: [WicGuid; 35] = [
    guids::BGR555_16BPP,
    guids::BGR565_16BPP,
    guids::BGR101010_32BPP,
    guids::BLACK_WHITE,
    guids::GRAY_2BPP,
    guids::GRAY_4BPP,
    guids::GRAY_8BPP,
    guids::GRAY_16BPP,
    guids::GRAY_16BPP_FIXED_POINT,
    guids::GRAY_16BPP_HALF,
    guids::GRAY_32BPP_FLOAT,
    guids::GRAY_32BPP_FIXED_POINT,
    guids::RGBE_32BPP,
    guids::RGB_24BPP,
    guids::BGR_24BPP,
    guids::BGR_32BPP,
    guids::RGB_48BPP,
    guids::BGR_48BPP,
    guids::RGB_48BPP_FIXED_POINT,
    guids::BGR_48BPP_FIXED_POINT,
    guids::RGB_48BPP_HALF,
    guids::RGB_64BPP_FIXED_POINT,
    guids::RGB_64BPP_HALF,
    guids::RGB_96BPP_FIXED_POINT,
    guids::RGB_128BPP_FLOAT,
    guids::RGB_128BPP_FIXED_POINT,
    guids::RGB_32BPP,
    guids::RGB_64BPP,
    guids::RGB_96BPP_FLOAT,
    guids::CMYK_32BPP,
    guids::CMYK_64BPP,
    guids::Y_8BPP,
    guids::CB_8BPP,
    guids::CR_8BPP,
    guids::CBCR_16BPP,
];

/// `SkAlphaType` integer constants matching `include/core/SkAlphaType.h`.
pub const SK_ALPHA_TYPE_OPAQUE: u32 = 1;
pub const SK_ALPHA_TYPE_PREMUL: u32 = 2;
pub const SK_ALPHA_TYPE_UNPREMUL: u32 = 3;

/// `SkEncodedOrigin` constants matching `include/codec/SkEncodedOrigin.h`.
pub const SK_ENCODED_ORIGIN_TOP_LEFT: u32 = 1;
pub const SK_ENCODED_ORIGIN_LAST: u32 = 8;
pub const SK_ENCODED_ORIGIN_DEFAULT: u32 = SK_ENCODED_ORIGIN_TOP_LEFT;

/// Win32 `VT_UI2`.
pub const WIN32_VT_UI2: u16 = 18;

/// Returns `true` if `guid` is one of the 35 opaque WIC pixel formats.
pub fn is_opaque_wic_pixel_format(guid: &WicGuid) -> bool {
    ALL_OPAQUE_GUIDS.contains(guid)
}

/// Recommends `SkAlphaType` (`kOpaque_SkAlphaType` or `kPremul_SkAlphaType`) for a WIC format GUID.
pub fn recommended_alpha_type(guid: &WicGuid) -> u32 {
    if is_opaque_wic_pixel_format(guid) {
        SK_ALPHA_TYPE_OPAQUE
    } else {
        SK_ALPHA_TYPE_PREMUL
    }
}

/// Output WIC conversion format selected by `ImageGeneratorWIC::onGetPixels`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputWicFormat {
    /// `GUID_WICPixelFormat32bppPBGRA`
    Pbgra32 = 0,
    /// `GUID_WICPixelFormat32bppBGRA`
    Bgra32 = 1,
}

/// Selects target WIC output pixel format based on requested `SkAlphaType`.
pub fn select_output_wic_format(alpha_type: u32) -> OutputWicFormat {
    if alpha_type == SK_ALPHA_TYPE_UNPREMUL {
        OutputWicFormat::Bgra32
    } else {
        OutputWicFormat::Pbgra32
    }
}

/// Validates EXIF orientation metadata (`PROPVARIANT` with `vt == VT_UI2`).
pub fn validate_encoded_origin(query_succeeded: bool, vt: u16, ui_val: u16) -> u32 {
    if query_succeeded && vt == WIN32_VT_UI2 {
        let v = ui_val as u32;
        if (SK_ENCODED_ORIGIN_TOP_LEFT..=SK_ENCODED_ORIGIN_LAST).contains(&v) {
            return v;
        }
    }
    SK_ENCODED_ORIGIN_DEFAULT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_and_alpha_format_classification() {
        assert_eq!(ALL_OPAQUE_GUIDS.len(), 35);
        // Verify all 35 entries are distinct
        for i in 0..ALL_OPAQUE_GUIDS.len() {
            for j in (i + 1)..ALL_OPAQUE_GUIDS.len() {
                assert_ne!(ALL_OPAQUE_GUIDS[i], ALL_OPAQUE_GUIDS[j]);
            }
        }
        assert!(is_opaque_wic_pixel_format(&guids::BGR_24BPP));
        assert!(is_opaque_wic_pixel_format(&guids::BGR_48BPP));
        assert!(is_opaque_wic_pixel_format(&guids::GRAY_32BPP_FLOAT));
        assert!(is_opaque_wic_pixel_format(&guids::GRAY_32BPP_FIXED_POINT));
        assert!(is_opaque_wic_pixel_format(&guids::RGB_32BPP));
        assert!(is_opaque_wic_pixel_format(&guids::CBCR_16BPP));
        assert!(!is_opaque_wic_pixel_format(&guids::BGRA_32BPP));
        assert!(!is_opaque_wic_pixel_format(&guids::PBGRA_32BPP));

        assert_eq!(recommended_alpha_type(&guids::BGR565_16BPP), SK_ALPHA_TYPE_OPAQUE);
        assert_eq!(recommended_alpha_type(&guids::BGRA_32BPP), SK_ALPHA_TYPE_PREMUL);
    }

    #[test]
    fn output_format_and_origin_validation() {
        assert_eq!(select_output_wic_format(SK_ALPHA_TYPE_PREMUL), OutputWicFormat::Pbgra32);
        assert_eq!(select_output_wic_format(SK_ALPHA_TYPE_OPAQUE), OutputWicFormat::Pbgra32);
        assert_eq!(select_output_wic_format(SK_ALPHA_TYPE_UNPREMUL), OutputWicFormat::Bgra32);

        assert_eq!(validate_encoded_origin(true, WIN32_VT_UI2, 6), 6);
        assert_eq!(validate_encoded_origin(true, WIN32_VT_UI2, 0), SK_ENCODED_ORIGIN_DEFAULT);
        assert_eq!(validate_encoded_origin(true, WIN32_VT_UI2, 9), SK_ENCODED_ORIGIN_DEFAULT);
        assert_eq!(validate_encoded_origin(false, WIN32_VT_UI2, 6), SK_ENCODED_ORIGIN_DEFAULT);
        assert_eq!(validate_encoded_origin(true, 3, 6), SK_ENCODED_ORIGIN_DEFAULT);
    }
}
