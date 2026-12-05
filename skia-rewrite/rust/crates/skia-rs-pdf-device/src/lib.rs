#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's PDF rendering/document/shader/bitmap modules (`P5.9`):
//!
//! - `graphic_state`: `SkPDFGraphicState.cpp` (ExtGState dict params, blend mode mapping, SMask)
//! - `stack_state`: `SkPDFGraphicStackState.cpp` (`q`/`Q`/`cm`/`W`/`W*`/`n`, clip/matrix/state diffing)
//! - `form_xobject`: `SkPDFFormXObject.cpp` (Form XObject `/BBox`, `/Matrix`, `/Resources`, `/Group`)
//! - `bitmap`: `SkPDFBitmap.cpp` (pixel extraction, neighbor color averaging, JPEG/Flate/SMask)
//! - `gradient`: `SkPDFGradientShader.cpp` (PostScript Type 4 functions, Type 2/3 stitch functions, stop normalization)
//! - `shader`: `SkPDFShader.cpp` (image tiling/clamping/mirroring layout, fallback rasterization sizing)
//! - `device`: `SkPDFDevice.cpp` (MarkedContentManager, GlyphPositioner, blend compositing, draw operators)
//! - `document`: `SkPDFDocument.cpp` (OffsetMap, xref table, header/footer, page tree, subset tags, sRGB ICC)

pub mod bitmap;
pub mod device;
pub mod document;
pub mod form_xobject;
pub mod gradient;
pub mod graphic_state;
pub mod shader;
mod srgb_icm;
pub mod stack_state;
