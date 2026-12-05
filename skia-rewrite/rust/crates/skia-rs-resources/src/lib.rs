#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's `modules/skresources/` and `modules/audioplayer/`
//! modules (`P5.4`).
//!
//! - [`resources`]: Path resolution (`FileResourceProvider`), base64 `data:` URI decoding
//!   (`DataURIResourceProviderProxy`), asset cache table (`CachingResourceProvider`),
//!   and `ImageDecodeStrategy` pre-decode / downscale planning (`MultiFrameImageAsset`).
//! - [`anim_player`]: `SkAnimCodecPlayer` frame timing accumulation, binary-search seek
//!   with wraparound, EXIF orientation dimensions/matrices, alpha promotion, and prior-frame
//!   dependency planning.
//! - [`audio_player`]: `SkAudioPlayer` playback/rate/volume/time clamping state machine and
//!   null fallback backend.

pub mod anim_player;
pub mod audio_player;
pub mod resources;
