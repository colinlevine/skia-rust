#![forbid(unsafe_code)]
//! Pure safe Rust implementation of Windows XPS document & device logic (`P6B.4`).
//!
//! Ports all non-COM logic from:
//! - `src/xps/SkXPSDevice.cpp`
//! - `src/xps/SkXPSDocument.cpp`
//!
//! Covers:
//! - XPS primitive value types (`XpsPoint`, `XpsSize`, `XpsRect`, `XpsColor`, `XpsMatrix`,
//!   `XpsDash`), tile-mode/spread-method/fill-rule/cap/join mappings, and stroke/path predicates
//! - Document & sheet DPI/meter coordinate scaling, PPM mask rasterization scaling, clip/layer
//!   opacity tracking, and `drawImageRect` source/destination clipping
//! - Deterministic/random GUID formatting, OPC part URI generation, and XPS resource dictionary
//!   key deduplication
//! - Solid, linear/radial gradient (including perspective stop-offset projection and non-affine
//!   vector-mapped radii), and image/clamp visual brush geometry planning
//! - Path contour/figure construction, quad/rect geometry, and conic-to-quadratic subdivision
//! - Glyph run centem layout, text transform/clip planning, TTC detection, and SFNT/TTC binary
//!   rewriting after `CreateFontPackage` subsetting

pub mod brush;
pub mod document;
pub mod geometry;
pub mod glyphs;
pub mod types;
pub mod uri;
