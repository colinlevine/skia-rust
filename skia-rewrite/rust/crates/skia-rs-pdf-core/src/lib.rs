#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's PDF core/font/tag/metadata/deflate modules (`P5.8`):
//!
//! - `clusterator`: `SkClusterator.cpp`
//! - `deflate`: `SkDeflate.cpp` buffering/state machine (calls `third_party/zlib` across FFI)
//! - `types`: `SkPDFTypes.cpp` (string/name escaping, UTF-8/UTF-16BE, PDF serialization helpers)
//! - `utils`: `SkPDFUtils.cpp` + `SkKeyedImage.cpp` + `SkFloatToDecimal`
//! - `metadata`: `SkPDFMetadata.cpp` (PDF dates, ISO-8601, XML escaping, UUID/MD5, XMP)
//! - `resource_dict`: `SkPDFResourceDict.cpp`
//! - `tag`: `SkPDFTag.cpp` (structure element tree, parent tree, IDTree, outlines)
//! - `font`: `SkPDFFont.cpp` + `SkPDFSubsetFont.cpp` logic (calls `third_party/harfbuzz` across FFI)
//! - `type1_font`: `SkPDFType1Font.cpp` (PFB/PFA parsing & binary conversion)
//! - `cid_widths`: `SkPDFMakeCIDGlyphWidthsArray.cpp`
//! - `to_unicode`: `SkPDFMakeToUnicodeCmap.cpp`

pub mod cid_widths;
pub mod clusterator;
pub mod deflate;
pub mod font;
pub mod fxhash;
pub mod metadata;
pub mod pdf_obj;
pub mod resource_dict;
pub mod tag;
pub mod to_unicode;
pub mod type1_font;
pub mod types;
pub mod utils;
