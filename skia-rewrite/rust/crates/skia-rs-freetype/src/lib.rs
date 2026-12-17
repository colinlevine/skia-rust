#![forbid(unsafe_code)]

//! Pure-Rust FreeType font host logic (`P6A.8`: `SkFontHost_FreeType.cpp` +
//! `SkFontHost_FreeType_common.cpp`).
//!
//! Contains `#![forbid(unsafe_code)]` implementations of:
//! - Fixed-point `16.16` / `26.6` arithmetic (`fixed`)
//! - Load-flag selection, `onFilterRec`, bitmap strike selection, matrix22 conversion,
//!   and LCD/outline clipping plans (`flags`)
//! - Glyph bitmap unpacking (MONO/GRAY/LCD/LCD_V/BGRA), LCD16 packing, A8->A1 downsampling,
//!   and A8 gamma preblend (`bitmap`)
//! - Outline-to-path curve decomposition & `SkFTGeometrySink` semantics (`outline`)
//! - Font metrics & advanced typeface metrics calculation (`metrics`)
//! - Variation axis clamping, CSS-fonts-4 coordinate resolution, `scanInstance` style
//!   inference, PostScript weight lookup, and palette override resolution (`variation`)
//! - COLRv0/COLRv1 paint preparation, gradient math, transforms, ClipBox bounds,
//!   and OT-SVG glyph transform matrix (`colr`)

pub mod bitmap;
pub mod colr;
pub mod fixed;
pub mod flags;
pub mod metrics;
pub mod outline;
pub mod variation;
