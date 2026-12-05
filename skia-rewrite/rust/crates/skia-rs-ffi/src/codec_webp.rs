//! C++/Rust FFI bindings for `skia-rs-codec-webp` (`P2.6`) with direct `libwebp` C ABI invocation.

use skia_rs_codec_core::types::CodecResult;
use skia_rs_codec_meta::color_profile::DataSpace;
use skia_rs_codec_webp::{
    container::{self, RiffHeaderReader, RiffStepKind},
    decoder,
    encoder::{self, WebpImportStrategy},
    types::WebpCompression,
};
use skia_rs_color::image_info::{AlphaType, ColorType};
use skia_rs_geometry::IRect;

#[cfg(feature = "libwebp")]
use skia_rs_codec_meta::exif;
#[cfg(feature = "libwebp")]
use skia_rs_codec_webp::{
    animation,
    encoder::{WebpAnimatedEncodeState, WebpEncodePlan, WebpScanlineConvertKind},
    types::{Vp8StatusCode, WebpDemuxState, WebpMuxAnimBlend, WebpMuxAnimDispose},
};
#[cfg(feature = "libwebp")]
use skia_rs_geometry::ISize;

#[cfg(feature = "libwebp")]
mod webp_c {
    use std::ffi::{c_char, c_int, c_void};

    pub const WEBP_DEMUX_ABI_VERSION: c_int = 0x0107;
    pub const WEBP_DECODER_ABI_VERSION: c_int = 0x0209;
    pub const WEBP_ENCODER_ABI_VERSION: c_int = 0x020f;
    pub const WEBP_MUX_ABI_VERSION: c_int = 0x0109;

    pub const WEBP_FF_FORMAT_FLAGS: c_int = 0;
    pub const WEBP_FF_CANVAS_WIDTH: c_int = 1;
    pub const WEBP_FF_CANVAS_HEIGHT: c_int = 2;
    pub const WEBP_FF_LOOP_COUNT: c_int = 3;
    pub const WEBP_FF_FRAME_COUNT: c_int = 5;

    pub const WEBP_DEMUX_PARSE_ERROR: c_int = -1;
    pub const VP8_STATUS_SUSPENDED: c_int = 5;
    pub const WEBP_PRESET_DEFAULT: c_int = 0;
    pub const WEBP_MUX_OK: c_int = 1;

    #[repr(C)]
    pub struct WebPDemuxer {
        _opaque: [u8; 0],
    }
    #[repr(C)]
    pub struct WebPIDecoder {
        _opaque: [u8; 0],
    }
    #[repr(C)]
    pub struct WebPMux {
        _opaque: [u8; 0],
    }
    #[repr(C)]
    pub struct WebPAnimEncoder {
        _opaque: [u8; 0],
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPData {
        pub bytes: *const u8,
        pub size: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPBitstreamFeatures {
        pub width: c_int,
        pub height: c_int,
        pub has_alpha: c_int,
        pub has_animation: c_int,
        pub format: c_int,
        pub pad: [u32; 5],
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPRGBABuffer {
        pub rgba: *mut u8,
        pub stride: c_int,
        pub size: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPYUVABuffer {
        pub y: *mut u8,
        pub u: *mut u8,
        pub v: *mut u8,
        pub a: *mut u8,
        pub y_stride: c_int,
        pub u_stride: c_int,
        pub v_stride: c_int,
        pub a_stride: c_int,
        pub y_size: usize,
        pub u_size: usize,
        pub v_size: usize,
        pub a_size: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub union WebPDecBufferUnion {
        pub rgba: WebPRGBABuffer,
        pub yuva: WebPYUVABuffer,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPDecBuffer {
        pub colorspace: c_int,
        pub width: c_int,
        pub height: c_int,
        pub is_external_memory: c_int,
        pub u: WebPDecBufferUnion,
        pub pad: [u32; 4],
        pub private_memory: *mut u8,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPDecoderOptions {
        pub bypass_filtering: c_int,
        pub no_fancy_upsampling: c_int,
        pub use_cropping: c_int,
        pub crop_left: c_int,
        pub crop_top: c_int,
        pub crop_width: c_int,
        pub crop_height: c_int,
        pub use_scaling: c_int,
        pub scaled_width: c_int,
        pub scaled_height: c_int,
        pub use_threads: c_int,
        pub dithering_strength: c_int,
        pub flip: c_int,
        pub alpha_dithering_strength: c_int,
        pub pad: [u32; 5],
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPDecoderConfig {
        pub input: WebPBitstreamFeatures,
        pub output: WebPDecBuffer,
        pub options: WebPDecoderOptions,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPIterator {
        pub frame_num: c_int,
        pub num_frames: c_int,
        pub x_offset: c_int,
        pub y_offset: c_int,
        pub width: c_int,
        pub height: c_int,
        pub duration: c_int,
        pub dispose_method: c_int,
        pub complete: c_int,
        pub fragment: WebPData,
        pub has_alpha: c_int,
        pub blend_method: c_int,
        pub pad: [u32; 2],
        pub private_: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPChunkIterator {
        pub chunk_num: c_int,
        pub num_chunks: c_int,
        pub chunk: WebPData,
        pub pad: [u32; 6],
        pub private_: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPConfig {
        pub lossless: c_int,
        pub quality: f32,
        pub method: c_int,
        pub image_hint: c_int,
        pub target_size: c_int,
        pub target_psnr: f32,
        pub segments: c_int,
        pub sns_strength: c_int,
        pub filter_strength: c_int,
        pub filter_sharpness: c_int,
        pub filter_type: c_int,
        pub autofilter: c_int,
        pub alpha_compression: c_int,
        pub alpha_filtering: c_int,
        pub alpha_quality: c_int,
        pub pass: c_int,
        pub show_compressed: c_int,
        pub preprocessing: c_int,
        pub partitions: c_int,
        pub partition_limit: c_int,
        pub emulate_jpeg_size: c_int,
        pub thread_level: c_int,
        pub low_memory: c_int,
        pub near_lossless: c_int,
        pub exact: c_int,
        pub use_delta_palette: c_int,
        pub use_sharp_yuv: c_int,
        pub qmin: c_int,
        pub qmax: c_int,
    }

    pub type WebPWriterFunction =
        Option<unsafe extern "C" fn(*const u8, usize, *const WebPPicture) -> c_int>;
    pub type WebPProgressHook = Option<unsafe extern "C" fn(c_int, *const WebPPicture) -> c_int>;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WebPPicture {
        pub use_argb: c_int,
        pub colorspace: c_int,
        pub width: c_int,
        pub height: c_int,
        pub y: *mut u8,
        pub u: *mut u8,
        pub v: *mut u8,
        pub y_stride: c_int,
        pub uv_stride: c_int,
        pub a: *mut u8,
        pub a_stride: c_int,
        pub pad1: [u32; 2],
        pub argb: *mut u32,
        pub argb_stride: c_int,
        pub pad2: [u32; 3],
        pub writer: WebPWriterFunction,
        pub custom_ptr: *mut c_void,
        pub extra_info_type: c_int,
        pub extra_info: *mut u8,
        pub stats: *mut c_void,
        pub error_code: c_int,
        pub progress_hook: WebPProgressHook,
        pub user_data: *mut c_void,
        pub pad3: [u32; 3],
        pub pad4: *mut u8,
        pub pad5: *mut u8,
        pub pad6: [u32; 8],
        pub memory_: *mut c_void,
        pub memory_argb_: *mut c_void,
        pub pad7: [*mut c_void; 2],
    }

    // Compile-time ABI layout verification against `third_party/externals/libwebp/src/webp/*.h` (64-bit).
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(std::mem::size_of::<WebPData>() == 16);
        assert!(std::mem::size_of::<WebPBitstreamFeatures>() == 40);
        assert!(std::mem::size_of::<WebPDecBuffer>() == 120);
        assert!(std::mem::size_of::<WebPDecoderOptions>() == 76);
        assert!(std::mem::size_of::<WebPDecoderConfig>() == 240);
        assert!(std::mem::size_of::<WebPIterator>() == 80);
        assert!(std::mem::size_of::<WebPChunkIterator>() == 56);
        assert!(std::mem::size_of::<WebPConfig>() == 116);
        assert!(std::mem::size_of::<WebPPicture>() == 256);
    };

    extern "C" {
        pub fn WebPDemuxInternal(
            data: *const WebPData,
            allow_partial: c_int,
            state: *mut c_int,
            version: c_int,
        ) -> *mut WebPDemuxer;
        pub fn WebPDemuxDelete(dmux: *mut WebPDemuxer);
        pub fn WebPDemuxGetI(dmux: *const WebPDemuxer, feature: c_int) -> u32;
        pub fn WebPDemuxGetChunk(
            dmux: *const WebPDemuxer,
            fourcc: *const c_char,
            chunk_number: c_int,
            iter: *mut WebPChunkIterator,
        ) -> c_int;
        pub fn WebPDemuxReleaseChunkIterator(iter: *mut WebPChunkIterator);
        pub fn WebPDemuxGetFrame(
            dmux: *const WebPDemuxer,
            frame_number: c_int,
            iter: *mut WebPIterator,
        ) -> c_int;
        pub fn WebPDemuxReleaseIterator(iter: *mut WebPIterator);

        pub fn WebPGetFeaturesInternal(
            data: *const u8,
            data_size: usize,
            features: *mut WebPBitstreamFeatures,
            version: c_int,
        ) -> c_int;
        pub fn WebPInitDecoderConfigInternal(
            config: *mut WebPDecoderConfig,
            version: c_int,
        ) -> c_int;
        pub fn WebPFreeDecBuffer(buffer: *mut WebPDecBuffer);
        pub fn WebPIDecode(
            data: *const u8,
            data_size: usize,
            config: *mut WebPDecoderConfig,
        ) -> *mut WebPIDecoder;
        pub fn WebPIUpdate(idec: *mut WebPIDecoder, data: *const u8, data_size: usize) -> c_int;
        pub fn WebPIDecGetRGB(
            idec: *const WebPIDecoder,
            last_y: *mut c_int,
            width: *mut c_int,
            height: *mut c_int,
            stride: *mut c_int,
        ) -> *mut u8;
        pub fn WebPIDelete(idec: *mut WebPIDecoder);

        pub fn WebPConfigInitInternal(
            config: *mut WebPConfig,
            preset: c_int,
            quality: f32,
            version: c_int,
        ) -> c_int;
        pub fn WebPPictureInitInternal(picture: *mut WebPPicture, version: c_int) -> c_int;
        pub fn WebPPictureFree(picture: *mut WebPPicture);
        pub fn WebPPictureImportRGBX(
            picture: *mut WebPPicture,
            rgbx: *const u8,
            stride: c_int,
        ) -> c_int;
        pub fn WebPPictureImportRGBA(
            picture: *mut WebPPicture,
            rgba: *const u8,
            stride: c_int,
        ) -> c_int;
        pub fn WebPEncode(config: *const WebPConfig, picture: *mut WebPPicture) -> c_int;

        pub fn WebPNewInternal(version: c_int) -> *mut WebPMux;
        pub fn WebPMuxDelete(mux: *mut WebPMux);
        pub fn WebPMuxSetImage(
            mux: *mut WebPMux,
            bitstream: *const WebPData,
            copy_data: c_int,
        ) -> c_int;
        pub fn WebPMuxSetChunk(
            mux: *mut WebPMux,
            fourcc: *const c_char,
            chunk_data: *const WebPData,
            copy_data: c_int,
        ) -> c_int;
        pub fn WebPMuxAssemble(mux: *mut WebPMux, assembled_data: *mut WebPData) -> c_int;
        pub fn WebPFree(ptr: *mut c_void);

        pub fn WebPAnimEncoderNewInternal(
            width: c_int,
            height: c_int,
            enc_options: *const c_void,
            version: c_int,
        ) -> *mut WebPAnimEncoder;
        pub fn WebPAnimEncoderAdd(
            enc: *mut WebPAnimEncoder,
            frame: *mut WebPPicture,
            timestamp_ms: c_int,
            config: *const WebPConfig,
        ) -> c_int;
        pub fn WebPAnimEncoderAssemble(
            enc: *mut WebPAnimEncoder,
            webp_data: *mut WebPData,
        ) -> c_int;
        pub fn WebPAnimEncoderDelete(enc: *mut WebPAnimEncoder);
    }
}

// ============================================================================
// Public C ABI types emitted into `src/rust_bridge/gen/skia_rs_codec_webp.h`
// ============================================================================

pub struct SkiaRsWebpDecoder {
    #[cfg(feature = "libwebp")]
    demux: *mut webp_c::WebPDemuxer,
    #[cfg(feature = "libwebp")]
    width: i32,
    #[cfg(feature = "libwebp")]
    height: i32,
    #[cfg(feature = "libwebp")]
    failed: bool,
    #[cfg(feature = "libwebp")]
    icc_bytes: Vec<u8>,
    #[cfg(feature = "libwebp")]
    frames: Vec<SkiaRsWebpFrameDesc>,
    #[cfg(feature = "libwebp")]
    scratch: Vec<u8>,
    #[cfg(not(feature = "libwebp"))]
    _unused: u8,
}

impl Drop for SkiaRsWebpDecoder {
    fn drop(&mut self) {
        #[cfg(feature = "libwebp")]
        if !self.demux.is_null() {
            unsafe { webp_c::WebPDemuxDelete(self.demux) };
            self.demux = std::ptr::null_mut();
        }
    }
}

pub struct SkiaRsWebpAnimEncoder {
    #[cfg(feature = "libwebp")]
    enc: *mut webp_c::WebPAnimEncoder,
    #[cfg(feature = "libwebp")]
    state: WebpAnimatedEncodeState,
    #[cfg(not(feature = "libwebp"))]
    _unused: u8,
}

impl Drop for SkiaRsWebpAnimEncoder {
    fn drop(&mut self) {
        #[cfg(feature = "libwebp")]
        if !self.enc.is_null() {
            unsafe { webp_c::WebPAnimEncoderDelete(self.enc) };
            self.enc = std::ptr::null_mut();
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsWebpHeaderInfo {
    pub result: i32,
    pub width: i32,
    pub height: i32,
    pub encoded_color: i32,
    pub encoded_alpha: i32,
    pub origin: i32,
    pub icc_ptr: *const u8,
    pub icc_len: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsWebpFrameDesc {
    pub x_offset: i32,
    pub y_offset: i32,
    pub width: i32,
    pub height: i32,
    pub duration: i32,
    pub reported_alpha: i32,
    pub disposal_method: i32,
    pub blend: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsWebpDecodeOutcome {
    pub result: i32,
    pub rows_decoded: i32,
    pub write_rows_decoded_ptr: bool,
    pub rows_decoded_out: i32,
    pub scaled_width: i32,
    pub dst_byte_offset: usize,
    pub src_ptr: *const u8,
    pub src_row_bytes: usize,
    pub blend_active: bool,
    pub blend_use_tmp_xform_row: bool,
    pub blend_src_ct: i32,
    pub blend_premul_dst: bool,
    pub blend_premul_src: bool,
    pub blend_unpremul_dst: bool,
}

pub type SkiaRsWebpReadFn =
    Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void, buf: *mut u8, len: usize) -> usize>;
pub type SkiaRsWebpIsAtEndFn = Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void) -> bool>;
pub type SkiaRsWebpWriteFn =
    Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void, data: *const u8, len: usize) -> bool>;
pub type SkiaRsWebpFillBgFn = Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void)>;

// ============================================================================
// WebP Decoder FFI (`webp_decode`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_is_webp(buf: *const u8, len: usize) -> bool {
    if buf.is_null() || len == 0 {
        return false;
    }
    container::is_webp(std::slice::from_raw_parts(buf, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_webp_should_keep_color_profile(data_space: i32) -> bool {
    let ds = match data_space {
        0 => DataSpace::Rgb,
        1 => DataSpace::Cmyk,
        2 => DataSpace::Gray,
        3 => DataSpace::Other,
        _ => return false,
    };
    decoder::should_keep_color_profile(ds)
}

/// Drives `RiffHeaderReader` against a stream callback and writes the buffered bytes
/// via `write_fn`, setting `*out_only_header_parsed`. Returns `true` on valid header.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_read_header_from_stream(
    read_fn: SkiaRsWebpReadFn,
    is_at_end_fn: SkiaRsWebpIsAtEndFn,
    stream_ctx: *mut std::ffi::c_void,
    write_fn: SkiaRsWebpWriteFn,
    out_ctx: *mut std::ffi::c_void,
    out_only_header_parsed: *mut bool,
) -> bool {
    let (Some(read_cb), Some(at_end_cb), Some(write_cb)) = (read_fn, is_at_end_fn, write_fn) else {
        return false;
    };
    let mut reader = RiffHeaderReader::new();
    let mut buf = [0u8; 4096];
    let mut step = reader.next_step(at_end_cb(stream_ctx));
    while step.kind == RiffStepKind::NeedRead as i32 {
        let to_read = step.max_bytes.min(buf.len());
        let n = read_cb(stream_ctx, buf.as_mut_ptr(), to_read);
        if n > 0 && !write_cb(out_ctx, buf.as_ptr(), n) {
            return false;
        }
        step = reader.feed(&buf[..n], at_end_cb(stream_ctx));
    }
    if step.kind == RiffStepKind::Done as i32 {
        if !out_only_header_parsed.is_null() {
            *out_only_header_parsed = step.only_header_parsed;
        }
        return true;
    }
    false
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_create(
    data_ptr: *const u8,
    data_len: usize,
    out_hdr: *mut SkiaRsWebpHeaderInfo,
) -> *mut SkiaRsWebpDecoder {
    if out_hdr.is_null() {
        return std::ptr::null_mut();
    }
    *out_hdr = SkiaRsWebpHeaderInfo {
        result: CodecResult::InvalidInput as i32,
        origin: 1, // kDefault_SkEncodedOrigin (kTopLeft)
        ..Default::default()
    };
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (data_ptr, data_len);
        (*out_hdr).result = CodecResult::Unimplemented as i32;
        std::ptr::null_mut()
    }
    #[cfg(feature = "libwebp")]
    {
        if data_ptr.is_null() || data_len == 0 {
            return std::ptr::null_mut();
        }
        let webp_data = webp_c::WebPData {
            bytes: data_ptr,
            size: data_len,
        };
        let mut state: std::ffi::c_int = 0;
        let demux =
            webp_c::WebPDemuxInternal(&webp_data, 1, &mut state, webp_c::WEBP_DEMUX_ABI_VERSION);
        let demux_res = match WebpDemuxState::from_i32(state) {
            Some(s) => decoder::map_demux_state(s).unwrap_or(CodecResult::Success),
            None => CodecResult::InvalidInput,
        };
        if demux_res != CodecResult::Success || demux.is_null() {
            if !demux.is_null() {
                webp_c::WebPDemuxDelete(demux);
            }
            (*out_hdr).result = demux_res as i32;
            return std::ptr::null_mut();
        }

        let width = webp_c::WebPDemuxGetI(demux, webp_c::WEBP_FF_CANVAS_WIDTH) as i32;
        let height = webp_c::WebPDemuxGetI(demux, webp_c::WEBP_FF_CANVAS_HEIGHT) as i32;
        if !decoder::validate_canvas_dimensions(width, height) {
            webp_c::WebPDemuxDelete(demux);
            (*out_hdr).result = CodecResult::InvalidInput as i32;
            return std::ptr::null_mut();
        }

        let mut icc_bytes = Vec::new();
        {
            let mut ci: webp_c::WebPChunkIterator = std::mem::zeroed();
            if webp_c::WebPDemuxGetChunk(demux, b"ICCP\0".as_ptr().cast(), 1, &mut ci) != 0 {
                if !ci.chunk.bytes.is_null() && ci.chunk.size > 0 {
                    icc_bytes.extend_from_slice(std::slice::from_raw_parts(
                        ci.chunk.bytes,
                        ci.chunk.size,
                    ));
                }
            }
            webp_c::WebPDemuxReleaseChunkIterator(&mut ci);
        }

        let mut origin: i32 = 1; // kDefault_SkEncodedOrigin
        {
            let mut ci: webp_c::WebPChunkIterator = std::mem::zeroed();
            if webp_c::WebPDemuxGetChunk(demux, b"EXIF\0".as_ptr().cast(), 1, &mut ci) != 0 {
                if !ci.chunk.bytes.is_null() && ci.chunk.size > 0 {
                    let slice = std::slice::from_raw_parts(ci.chunk.bytes, ci.chunk.size);
                    if let Some(parsed) = exif::parse_encoded_origin(slice) {
                        origin = parsed as i32;
                    }
                }
            }
            webp_c::WebPDemuxReleaseChunkIterator(&mut ci);
        }

        let mut frame: webp_c::WebPIterator = std::mem::zeroed();
        if webp_c::WebPDemuxGetFrame(demux, 1, &mut frame) == 0 {
            webp_c::WebPDemuxReleaseIterator(&mut frame);
            webp_c::WebPDemuxDelete(demux);
            (*out_hdr).result = CodecResult::IncompleteInput as i32;
            return std::ptr::null_mut();
        }

        let mut features: webp_c::WebPBitstreamFeatures = std::mem::zeroed();
        let feat_status = webp_c::WebPGetFeaturesInternal(
            frame.fragment.bytes,
            frame.fragment.size,
            &mut features,
            webp_c::WEBP_DECODER_ABI_VERSION,
        );
        let fw = frame.width;
        let fh = frame.height;
        let f_has_alpha = frame.has_alpha != 0;
        webp_c::WebPDemuxReleaseIterator(&mut frame);

        let feat_res = match Vp8StatusCode::from_i32(feat_status) {
            Some(s) => decoder::map_features_status(s),
            None => CodecResult::InvalidInput,
        };
        if feat_res != CodecResult::Success {
            webp_c::WebPDemuxDelete(demux);
            (*out_hdr).result = feat_res as i32;
            return std::ptr::null_mut();
        }

        let Some((enc_color, enc_alpha)) =
            decoder::classify_encoded_info(width, height, fw, fh, f_has_alpha, features.format)
        else {
            webp_c::WebPDemuxDelete(demux);
            (*out_hdr).result = CodecResult::InvalidInput as i32;
            return std::ptr::null_mut();
        };

        let boxed = Box::new(SkiaRsWebpDecoder {
            demux,
            width,
            height,
            failed: false,
            icc_bytes,
            frames: Vec::new(),
            scratch: Vec::new(),
        });
        let raw = Box::into_raw(boxed);
        *out_hdr = SkiaRsWebpHeaderInfo {
            result: CodecResult::Success as i32,
            width,
            height,
            encoded_color: enc_color as i32,
            encoded_alpha: enc_alpha as i32,
            origin,
            icc_ptr: if (*raw).icc_bytes.is_empty() {
                std::ptr::null()
            } else {
                (*raw).icc_bytes.as_ptr()
            },
            icc_len: (*raw).icc_bytes.len(),
        };
        raw
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_free(dec: *mut SkiaRsWebpDecoder) {
    if !dec.is_null() {
        drop(Box::from_raw(dec));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_update_data(
    dec: *mut SkiaRsWebpDecoder,
    data_ptr: *const u8,
    data_len: usize,
) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (dec, data_ptr, data_len);
        false
    }
    #[cfg(feature = "libwebp")]
    {
        if dec.is_null() || data_ptr.is_null() {
            return false;
        }
        let d = &mut *dec;
        let webp_data = webp_c::WebPData {
            bytes: data_ptr,
            size: data_len,
        };
        let mut state: std::ffi::c_int = 0;
        let new_demux =
            webp_c::WebPDemuxInternal(&webp_data, 1, &mut state, webp_c::WEBP_DEMUX_ABI_VERSION);
        if !d.demux.is_null() {
            webp_c::WebPDemuxDelete(d.demux);
        }
        d.demux = new_demux;
        state != webp_c::WEBP_DEMUX_PARSE_ERROR
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_is_animated(dec: *const SkiaRsWebpDecoder) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = dec;
        false
    }
    #[cfg(feature = "libwebp")]
    {
        if dec.is_null() || (*dec).demux.is_null() {
            return false;
        }
        let flags = webp_c::WebPDemuxGetI((*dec).demux, webp_c::WEBP_FF_FORMAT_FLAGS);
        animation::is_animated(flags)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_repetition_count(
    dec: *const SkiaRsWebpDecoder,
) -> i32 {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = dec;
        0
    }
    #[cfg(feature = "libwebp")]
    {
        if dec.is_null() || (*dec).demux.is_null() {
            return 0;
        }
        let flags = webp_c::WebPDemuxGetI((*dec).demux, webp_c::WEBP_FF_FORMAT_FLAGS);
        if !animation::is_animated(flags) {
            return 0;
        }
        let loop_count = webp_c::WebPDemuxGetI((*dec).demux, webp_c::WEBP_FF_LOOP_COUNT) as i32;
        animation::compute_repetition_count(flags, loop_count)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_has_failed(dec: *const SkiaRsWebpDecoder) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = dec;
        true
    }
    #[cfg(feature = "libwebp")]
    {
        dec.is_null() || (*dec).failed
    }
}

/// Populates any newly available animated frames starting from `old_count`.
/// Writes a slice `(out_ptr, out_new_count)` of only the newly added frames.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_decoder_populate_frames(
    dec: *mut SkiaRsWebpDecoder,
    old_count: usize,
    out_ptr: *mut *const SkiaRsWebpFrameDesc,
    out_new_count: *mut usize,
) {
    if !out_ptr.is_null() {
        *out_ptr = std::ptr::null();
    }
    if !out_new_count.is_null() {
        *out_new_count = 0;
    }
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (dec, old_count);
    }
    #[cfg(feature = "libwebp")]
    {
        if dec.is_null() || (*dec).demux.is_null() || (*dec).failed {
            return;
        }
        let d = &mut *dec;
        let frame_count = webp_c::WebPDemuxGetI(d.demux, webp_c::WEBP_FF_FRAME_COUNT) as usize;
        if old_count >= frame_count {
            return;
        }
        d.frames.clear();
        d.frames.reserve(frame_count - old_count);
        for i in old_count..frame_count {
            let mut iter: webp_c::WebPIterator = std::mem::zeroed();
            if webp_c::WebPDemuxGetFrame(d.demux, (i + 1) as std::ffi::c_int, &mut iter) == 0 {
                webp_c::WebPDemuxReleaseIterator(&mut iter);
                d.failed = true;
                break;
            }
            let dispose = WebpMuxAnimDispose::from_i32(iter.dispose_method)
                .unwrap_or(WebpMuxAnimDispose::None);
            let blend =
                WebpMuxAnimBlend::from_i32(iter.blend_method).unwrap_or(WebpMuxAnimBlend::NoBlend);
            let meta = animation::map_frame_metadata(iter.has_alpha != 0, dispose, blend);
            d.frames.push(SkiaRsWebpFrameDesc {
                x_offset: iter.x_offset,
                y_offset: iter.y_offset,
                width: iter.width,
                height: iter.height,
                duration: iter.duration,
                reported_alpha: meta.reported_alpha,
                disposal_method: meta.disposal_method,
                blend: meta.blend,
            });
            webp_c::WebPDemuxReleaseIterator(&mut iter);
        }
        if !out_ptr.is_null() && !d.frames.is_empty() {
            *out_ptr = d.frames.as_ptr();
        }
        if !out_new_count.is_null() {
            *out_new_count = d.frames.len();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_get_valid_subset(
    bounds_w: i32,
    bounds_h: i32,
    left: *mut i32,
    top: *mut i32,
    right: *mut i32,
    bottom: *mut i32,
) -> bool {
    if left.is_null() || top.is_null() || right.is_null() || bottom.is_null() {
        return false;
    }
    let bounds = IRect::make_ltrb(0, 0, bounds_w, bounds_h);
    let mut desired = IRect::make_ltrb(*left, *top, *right, *bottom);
    if !decoder::get_valid_subset(bounds, &mut desired) {
        return false;
    }
    *left = desired.left;
    *top = desired.top;
    *right = desired.right;
    *bottom = desired.bottom;
    true
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_webp_decoder_decode_frame(
    dec: *mut SkiaRsWebpDecoder,
    frame_index: i32,
    independent: bool,
    has_subset: bool,
    subset_left: i32,
    subset_top: i32,
    subset_right: i32,
    subset_bottom: i32,
    dst_w: i32,
    dst_h: i32,
    dst_ct: i32,
    dst_at: i32,
    dst_ptr: *mut u8,
    dst_row_bytes: usize,
    dst_byte_size: usize,
    has_color_xform: bool,
    fill_bg_fn: SkiaRsWebpFillBgFn,
    fill_bg_ctx: *mut std::ffi::c_void,
    out: *mut SkiaRsWebpDecodeOutcome,
) -> i32 {
    if out.is_null() {
        return CodecResult::InvalidInput as i32;
    }
    *out = SkiaRsWebpDecodeOutcome {
        result: CodecResult::InvalidInput as i32,
        ..Default::default()
    };
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (
            dec,
            frame_index,
            independent,
            has_subset,
            subset_left,
            subset_top,
            subset_right,
            subset_bottom,
            dst_w,
            dst_h,
            dst_ct,
            dst_at,
            dst_ptr,
            dst_row_bytes,
            dst_byte_size,
            has_color_xform,
            fill_bg_fn,
            fill_bg_ctx,
        );
        (*out).result = CodecResult::Unimplemented as i32;
        CodecResult::Unimplemented as i32
    }
    #[cfg(feature = "libwebp")]
    {
        if dec.is_null() || (*dec).demux.is_null() || dst_ptr.is_null() {
            return CodecResult::InvalidInput as i32;
        }
        let (Some(ct), Some(at)) = (ColorType::from_i32(dst_ct), AlphaType::from_i32(dst_at))
        else {
            return CodecResult::InvalidInput as i32;
        };

        let d = &mut *dec;
        let mut config: webp_c::WebPDecoderConfig = std::mem::zeroed();
        if webp_c::WebPInitDecoderConfigInternal(&mut config, webp_c::WEBP_DECODER_ABI_VERSION) == 0
        {
            return CodecResult::InvalidInput as i32;
        }

        let mut frame: webp_c::WebPIterator = std::mem::zeroed();
        if webp_c::WebPDemuxGetFrame(d.demux, frame_index + 1, &mut frame) == 0 {
            webp_c::WebPDemuxReleaseIterator(&mut frame);
            webp_c::WebPFreeDecBuffer(&mut config.output);
            return CodecResult::InvalidInput as i32;
        }

        let blend =
            WebpMuxAnimBlend::from_i32(frame.blend_method).unwrap_or(WebpMuxAnimBlend::NoBlend);
        let frame_rect = IRect::make_ltrb(
            frame.x_offset,
            frame.y_offset,
            frame.x_offset.saturating_add(frame.width),
            frame.y_offset.saturating_add(frame.height),
        );
        let subset = if has_subset {
            Some(IRect::make_ltrb(
                subset_left,
                subset_top,
                subset_right,
                subset_bottom,
            ))
        } else {
            None
        };

        let plan = decoder::plan_get_pixels(
            ISize {
                width: d.width,
                height: d.height,
            },
            frame_rect,
            frame.has_alpha != 0,
            blend,
            independent,
            subset,
            ISize {
                width: dst_w,
                height: dst_h,
            },
            ct,
            at,
            dst_row_bytes,
            has_color_xform,
        );

        if plan.should_fill_bg {
            if let Some(fill_cb) = fill_bg_fn {
                fill_cb(fill_bg_ctx);
            }
        }
        if plan.early_return_success {
            webp_c::WebPDemuxReleaseIterator(&mut frame);
            webp_c::WebPFreeDecBuffer(&mut config.output);
            (*out).result = CodecResult::Success as i32;
            return CodecResult::Success as i32;
        }

        if plan.use_cropping {
            config.options.use_cropping = 1;
            config.options.crop_left = plan.crop_left;
            config.options.crop_top = plan.crop_top;
            config.options.crop_width = plan.crop_width;
            config.options.crop_height = plan.crop_height;
        }
        if plan.use_scaling {
            config.options.use_scaling = 1;
            config.options.scaled_width = plan.scaled_width;
            config.options.scaled_height = plan.scaled_height;
        }

        let webp_ct = ColorType::from_i32(plan.webp_ct).unwrap_or(ct);
        let webp_bpp = skia_rs_color::image_info::color_type_bytes_per_pixel(webp_ct) as usize;
        let (buf_ptr, buf_stride, buf_size) = if plan.needs_temp_decode_buffer {
            let stride = (dst_w.max(0) as usize).saturating_mul(webp_bpp);
            let total = stride.saturating_mul(dst_h.max(0) as usize);
            d.scratch.resize(total, 0);
            let offset = (plan.dst_y.max(0) as usize)
                .saturating_mul(stride)
                .saturating_add((plan.dst_x.max(0) as usize).saturating_mul(webp_bpp));
            if offset > total {
                webp_c::WebPDemuxReleaseIterator(&mut frame);
                webp_c::WebPFreeDecBuffer(&mut config.output);
                return CodecResult::InvalidInput as i32;
            }
            (d.scratch.as_mut_ptr().add(offset), stride, total - offset)
        } else {
            let offset = (plan.dst_y.max(0) as usize)
                .saturating_mul(dst_row_bytes)
                .saturating_add((plan.dst_x.max(0) as usize).saturating_mul(webp_bpp));
            if offset > dst_byte_size {
                webp_c::WebPDemuxReleaseIterator(&mut frame);
                webp_c::WebPFreeDecBuffer(&mut config.output);
                return CodecResult::InvalidInput as i32;
            }
            (
                dst_ptr.add(offset),
                dst_row_bytes,
                dst_byte_size - offset,
            )
        };

        config.output.colorspace = plan.csp_mode;
        config.output.is_external_memory = 1;
        config.output.u.rgba = webp_c::WebPRGBABuffer {
            rgba: buf_ptr,
            stride: buf_stride as std::ffi::c_int,
            size: buf_size,
        };

        let idec = webp_c::WebPIDecode(std::ptr::null(), 0, &mut config);
        if idec.is_null() {
            webp_c::WebPDemuxReleaseIterator(&mut frame);
            webp_c::WebPFreeDecBuffer(&mut config.output);
            return CodecResult::InvalidInput as i32;
        }

        let status = webp_c::WebPIUpdate(idec, frame.fragment.bytes, frame.fragment.size);
        let mut idec_rows: std::ffi::c_int = 0;
        let got_rgb = if status == webp_c::VP8_STATUS_SUSPENDED {
            !webp_c::WebPIDecGetRGB(
                idec,
                &mut idec_rows,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
            .is_null()
        } else {
            false
        };

        webp_c::WebPIDelete(idec);
        webp_c::WebPDemuxReleaseIterator(&mut frame);
        webp_c::WebPFreeDecBuffer(&mut config.output);

        let st = Vp8StatusCode::from_i32(status).unwrap_or(Vp8StatusCode::BitstreamError);
        let outcome =
            decoder::interpret_idec_update(st, plan.scaled_height, plan.dst_y, got_rgb, idec_rows);
        *out = SkiaRsWebpDecodeOutcome {
            result: outcome.result,
            rows_decoded: outcome.rows_decoded,
            write_rows_decoded_ptr: outcome.write_rows_decoded_ptr,
            rows_decoded_out: outcome.rows_decoded_out,
            scaled_width: plan.scaled_width,
            dst_byte_offset: plan.dst_byte_offset,
            src_ptr: buf_ptr as *const u8,
            src_row_bytes: buf_stride,
            blend_active: plan.blend_plan.active,
            blend_use_tmp_xform_row: plan.blend_plan.use_tmp_xform_row,
            blend_src_ct: plan.blend_plan.blend_src_ct,
            blend_premul_dst: plan.blend_plan.premul_dst,
            blend_premul_src: plan.blend_plan.premul_src,
            blend_unpremul_dst: plan.blend_plan.unpremul_dst,
        };
        outcome.result
    }
}

// ============================================================================
// WebP Encoder FFI (`webp_encode`)
// ============================================================================

/// Returns `true` if `SkWebpEncoder` must first convert the pixmap via `SkPixmap::readPixels`
/// to `kRGBA_8888_SkColorType` + `kUnpremul_SkAlphaType` before calling `skia_rs_webp_encode_*`.
#[no_mangle]
pub extern "C" fn skia_rs_webp_encoder_needs_read_pixels(
    width: i32,
    height: i32,
    ct: i32,
    at: i32,
    has_addr: bool,
    row_bytes: usize,
    compression: i32,
    quality: f32,
    opt_method: i32,
    use_default_method_macro: bool,
) -> bool {
    let (Some(color_type), Some(alpha_type), Some(comp)) = (
        ColorType::from_i32(ct),
        AlphaType::from_i32(at),
        WebpCompression::from_i32(compression),
    ) else {
        return false;
    };
    let plan = encoder::plan_encode_picture(
        width,
        height,
        color_type,
        alpha_type,
        has_addr,
        row_bytes,
        comp,
        quality,
        opt_method,
        use_default_method_macro,
        false,
    );
    plan.valid && plan.import_strategy == WebpImportStrategy::ReadPixelsToRgba8888 as i32
}

#[cfg(feature = "libwebp")]
unsafe fn preprocess_picture(
    pic: &mut webp_c::WebPPicture,
    config: &mut webp_c::WebPConfig,
    width: i32,
    height: i32,
    ct: i32,
    at: i32,
    pixels: *const u8,
    byte_size: usize,
    row_bytes: usize,
    compression: i32,
    quality: f32,
    opt_method: i32,
    use_default_method_macro: bool,
) -> bool {
    let (Some(color_type), Some(alpha_type), Some(comp)) = (
        ColorType::from_i32(ct),
        AlphaType::from_i32(at),
        WebpCompression::from_i32(compression),
    ) else {
        return false;
    };
    let plan: WebpEncodePlan = encoder::plan_encode_picture(
        width,
        height,
        color_type,
        alpha_type,
        !pixels.is_null(),
        row_bytes,
        comp,
        quality,
        opt_method,
        use_default_method_macro,
        false,
    );
    if !plan.valid {
        return false;
    }

    pic.width = plan.width;
    pic.height = plan.height;
    config.lossless = plan.lossless;
    if plan.set_method {
        config.method = plan.method;
    }
    pic.use_argb = plan.use_argb;

    let ok = if plan.import_strategy == WebpImportStrategy::DirectRgbx as i32 {
        webp_c::WebPPictureImportRGBX(pic, pixels, row_bytes as std::ffi::c_int)
    } else if plan.import_strategy == WebpImportStrategy::DirectRgba as i32 {
        webp_c::WebPPictureImportRGBA(pic, pixels, row_bytes as std::ffi::c_int)
    } else if plan.import_strategy == WebpImportStrategy::RustConvertToRgba8888 as i32 {
        let Some(kind) = WebpScanlineConvertKind::from_i32(plan.convert_kind) else {
            return false;
        };
        let w = plan.width as usize;
        let h = plan.height as usize;
        let dst_rb = w.saturating_mul(4);
        let dst_len = dst_rb.saturating_mul(h);
        let mut tmp = vec![0u8; dst_len];
        let src = std::slice::from_raw_parts(pixels, byte_size);
        if !encoder::convert_image_to_rgba8888(kind, &mut tmp, dst_rb, src, row_bytes, w, h) {
            return false;
        }
        webp_c::WebPPictureImportRGBA(pic, tmp.as_ptr(), dst_rb as std::ffi::c_int)
    } else {
        return false;
    };
    ok != 0
}

#[cfg(feature = "libwebp")]
struct WriteCtx {
    write_fn: unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize) -> bool,
    ctx: *mut std::ffi::c_void,
}

#[cfg(feature = "libwebp")]
unsafe extern "C" fn webp_cb_writer(
    data: *const u8,
    data_size: usize,
    picture: *const webp_c::WebPPicture,
) -> std::ffi::c_int {
    let wctx = &*((*picture).custom_ptr as *const WriteCtx);
    if (wctx.write_fn)(wctx.ctx, data, data_size) {
        1
    } else {
        0
    }
}

#[cfg(feature = "libwebp")]
unsafe extern "C" fn webp_vec_writer(
    data: *const u8,
    data_size: usize,
    picture: *const webp_c::WebPPicture,
) -> std::ffi::c_int {
    let vec = &mut *((*picture).custom_ptr as *mut Vec<u8>);
    if !data.is_null() && data_size > 0 {
        vec.extend_from_slice(std::slice::from_raw_parts(data, data_size));
    }
    1
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_webp_encode_image(
    width: i32,
    height: i32,
    ct: i32,
    at: i32,
    pixels: *const u8,
    byte_size: usize,
    row_bytes: usize,
    compression: i32,
    quality: f32,
    opt_method: i32,
    use_default_method_macro: bool,
    icc_ptr: *const u8,
    icc_len: usize,
    write_fn: SkiaRsWebpWriteFn,
    write_ctx: *mut std::ffi::c_void,
) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (
            width,
            height,
            ct,
            at,
            pixels,
            byte_size,
            row_bytes,
            compression,
            quality,
            opt_method,
            use_default_method_macro,
            icc_ptr,
            icc_len,
            write_fn,
            write_ctx,
        );
        false
    }
    #[cfg(feature = "libwebp")]
    {
        let Some(wfn) = write_fn else {
            return false;
        };
        let mut config: webp_c::WebPConfig = std::mem::zeroed();
        if webp_c::WebPConfigInitInternal(
            &mut config,
            webp_c::WEBP_PRESET_DEFAULT,
            quality,
            webp_c::WEBP_ENCODER_ABI_VERSION,
        ) == 0
        {
            return false;
        }
        let mut pic: webp_c::WebPPicture = std::mem::zeroed();
        if webp_c::WebPPictureInitInternal(&mut pic, webp_c::WEBP_ENCODER_ABI_VERSION) == 0 {
            return false;
        }

        if !preprocess_picture(
            &mut pic,
            &mut config,
            width,
            height,
            ct,
            at,
            pixels,
            byte_size,
            row_bytes,
            compression,
            quality,
            opt_method,
            use_default_method_macro,
        ) {
            webp_c::WebPPictureFree(&mut pic);
            return false;
        }

        let has_icc = !icc_ptr.is_null() && icc_len > 0;
        let mux_plan = encoder::plan_mux(has_icc, false, false);

        if mux_plan.use_mux {
            let mut tmp_buf: Vec<u8> = Vec::new();
            pic.custom_ptr = (&mut tmp_buf as *mut Vec<u8>).cast();
            pic.writer = Some(webp_vec_writer);
            let enc_ok = webp_c::WebPEncode(&config, &mut pic) != 0;
            webp_c::WebPPictureFree(&mut pic);
            if !enc_ok {
                return false;
            }

            let mux = webp_c::WebPNewInternal(webp_c::WEBP_MUX_ABI_VERSION);
            if mux.is_null() {
                return false;
            }
            let encoded = webp_c::WebPData {
                bytes: tmp_buf.as_ptr(),
                size: tmp_buf.len(),
            };
            let mut ok = webp_c::WebPMuxSetImage(mux, &encoded, 0) == webp_c::WEBP_MUX_OK;
            if ok && mux_plan.write_iccp_chunk {
                let icc_chunk = webp_c::WebPData {
                    bytes: icc_ptr,
                    size: icc_len,
                };
                ok = webp_c::WebPMuxSetChunk(mux, b"ICCP\0".as_ptr().cast(), &icc_chunk, 0)
                    == webp_c::WEBP_MUX_OK;
            }
            let mut assembled = webp_c::WebPData {
                bytes: std::ptr::null(),
                size: 0,
            };
            if ok {
                ok = webp_c::WebPMuxAssemble(mux, &mut assembled) == webp_c::WEBP_MUX_OK;
            }
            webp_c::WebPMuxDelete(mux);
            if ok {
                ok = wfn(write_ctx, assembled.bytes, assembled.size);
            }
            if !assembled.bytes.is_null() {
                webp_c::WebPFree(assembled.bytes as *mut std::ffi::c_void);
            }
            ok
        } else {
            let mut wctx = WriteCtx {
                write_fn: wfn,
                ctx: write_ctx,
            };
            pic.custom_ptr = (&mut wctx as *mut WriteCtx).cast();
            pic.writer = Some(webp_cb_writer);
            let enc_ok = webp_c::WebPEncode(&config, &mut pic) != 0;
            webp_c::WebPPictureFree(&mut pic);
            enc_ok
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_anim_encoder_new(
    canvas_width: i32,
    canvas_height: i32,
) -> *mut SkiaRsWebpAnimEncoder {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (canvas_width, canvas_height);
        std::ptr::null_mut()
    }
    #[cfg(feature = "libwebp")]
    {
        let state = WebpAnimatedEncodeState::new(canvas_width, canvas_height);
        let enc = webp_c::WebPAnimEncoderNewInternal(
            state.canvas_width,
            state.canvas_height,
            std::ptr::null(),
            webp_c::WEBP_MUX_ABI_VERSION,
        );
        if enc.is_null() {
            return std::ptr::null_mut();
        }
        Box::into_raw(Box::new(SkiaRsWebpAnimEncoder { enc, state }))
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_anim_encoder_free(enc: *mut SkiaRsWebpAnimEncoder) {
    if !enc.is_null() {
        drop(Box::from_raw(enc));
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_webp_anim_encoder_add_frame(
    enc: *mut SkiaRsWebpAnimEncoder,
    width: i32,
    height: i32,
    ct: i32,
    at: i32,
    pixels: *const u8,
    byte_size: usize,
    row_bytes: usize,
    duration: i32,
    compression: i32,
    quality: f32,
    opt_method: i32,
    use_default_method_macro: bool,
) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (
            enc,
            width,
            height,
            ct,
            at,
            pixels,
            byte_size,
            row_bytes,
            duration,
            compression,
            quality,
            opt_method,
            use_default_method_macro,
        );
        false
    }
    #[cfg(feature = "libwebp")]
    {
        if enc.is_null() || (*enc).enc.is_null() {
            return false;
        }
        let e = &mut *enc;
        let Some(frame_ts) = e.state.next_frame_timestamp(width, height, duration) else {
            return false;
        };
        let mut config: webp_c::WebPConfig = std::mem::zeroed();
        if webp_c::WebPConfigInitInternal(
            &mut config,
            webp_c::WEBP_PRESET_DEFAULT,
            quality,
            webp_c::WEBP_ENCODER_ABI_VERSION,
        ) == 0
        {
            return false;
        }
        let mut pic: webp_c::WebPPicture = std::mem::zeroed();
        if webp_c::WebPPictureInitInternal(&mut pic, webp_c::WEBP_ENCODER_ABI_VERSION) == 0 {
            return false;
        }
        let mut ok = preprocess_picture(
            &mut pic,
            &mut config,
            width,
            height,
            ct,
            at,
            pixels,
            byte_size,
            row_bytes,
            compression,
            quality,
            opt_method,
            use_default_method_macro,
        );
        if ok {
            ok = webp_c::WebPEncode(&config, &mut pic) != 0;
        }
        if ok {
            ok = webp_c::WebPAnimEncoderAdd(e.enc, &mut pic, frame_ts, &config) != 0;
        }
        webp_c::WebPPictureFree(&mut pic);
        ok
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_webp_anim_encoder_finish(
    enc: *mut SkiaRsWebpAnimEncoder,
    write_fn: SkiaRsWebpWriteFn,
    write_ctx: *mut std::ffi::c_void,
) -> bool {
    #[cfg(not(feature = "libwebp"))]
    {
        let _ = (enc, write_fn, write_ctx);
        false
    }
    #[cfg(feature = "libwebp")]
    {
        let Some(wfn) = write_fn else {
            return false;
        };
        if enc.is_null() || (*enc).enc.is_null() {
            return false;
        }
        let e = &mut *enc;
        if webp_c::WebPAnimEncoderAdd(
            e.enc,
            std::ptr::null_mut(),
            e.state.timestamp,
            std::ptr::null(),
        ) == 0
        {
            return false;
        }
        let mut assembled = webp_c::WebPData {
            bytes: std::ptr::null(),
            size: 0,
        };
        if webp_c::WebPAnimEncoderAssemble(e.enc, &mut assembled) == 0 {
            if !assembled.bytes.is_null() {
                webp_c::WebPFree(assembled.bytes as *mut std::ffi::c_void);
            }
            return false;
        }
        webp_c::WebPAnimEncoderDelete(e.enc);
        e.enc = std::ptr::null_mut();
        let ok = wfn(write_ctx, assembled.bytes, assembled.size);
        if !assembled.bytes.is_null() {
            webp_c::WebPFree(assembled.bytes as *mut std::ffi::c_void);
        }
        ok
    }
}
