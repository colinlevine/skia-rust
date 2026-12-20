#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's `modules/skparagraph` core types and algorithms:
//! - `styles`: `StrutStyle`, `ParagraphStyle`, `TextStyle`, `TextShadow`, `PlaceholderStyle`,
//!   `Decoration`, `FontFeature`, scalar tolerance helpers, and UTF-16/UTF-8 conversion.
//! - `font_args`: `FontArguments` equality (with NaN == NaN) and hashing.
//! - `font_collection`: `FontCollection` face/variation/fallback caches (with bounded LRU),
//!   manager ordering, fallback resolution, and `TypefaceFontProvider` family/style registry.
//! - `cache`: `ParagraphCache` key hashing/equality (with float relaxation & NaN handling),
//!   O(1) bounded LRU eviction, hit/miss statistics, and text-editing detection.
//! - `one_line_shaper`: `OneLineShaper` unresolved/resolved run block queue, grapheme/cluster
//!   boundary expansion, gap filling, font-style merging, feature range adjustment,
//!   shaping-region splitting, emoji sequence detection, and fallback resolution state machine.

pub mod cache;
pub mod font_args;
pub mod font_collection;
pub mod fx_hash;
pub mod one_line_shaper;
pub mod styles;
