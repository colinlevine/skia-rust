//! C++/Rust FFI bindings for `skia-rs-codec-gif` (`P2.7`) with direct `wuffs` C ABI invocation.

use skia_rs_codec_core::types::{CodecResult, SelectionPolicy};
use skia_rs_codec_gif::{
    format,
    types::{self, IsAnimated},
};
use skia_rs_geometry::ISize;

#[cfg(feature = "wuffs")]
use skia_rs_codec_gif::{
    io_buf::{self, IoBufferMeta, SeekBufferAction},
    state_machine::{FrameCountStepAction, GifCodecState},
    types::{WuffsFrameConfigInput, WuffsRectU32, WuffsStatusKind},
};
#[cfg(feature = "wuffs")]
use skia_rs_color::image_info::ColorType;

#[cfg(feature = "wuffs")]
mod wuffs_c {
    use std::ffi::{c_char, c_void};

    pub const WUFFS_VERSION: u64 = 0x000030003;
    pub const WUFFS_GIF__QUIRK_IGNORE_TOO_MUCH_PIXEL_DATA: u32 = 1041635331;
    pub const WUFFS_BASE__PIXEL_SUBSAMPLING__NONE: u32 = 0x00000000;
    pub const WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH: usize = 1024;
    pub const WUFFS_BASE__PIXEL_FORMAT__INDEXED__COLOR_PLANE: usize = 3;

    const BITS_PER_CHANNEL: [u32; 16] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x0A, 0x0C, 0x10, 0x18, 0x20, 0x30,
        0x40,
    ];

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WuffsStatus {
        pub repr: *const c_char,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsEmptyStruct {
        pub private_impl: u8,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WuffsSliceU8 {
        pub ptr: *mut u8,
        pub len: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WuffsTableU8 {
        pub ptr: *mut u8,
        pub width: usize,
        pub height: usize,
        pub stride: usize,
    }

    impl Default for WuffsTableU8 {
        fn default() -> Self {
            Self {
                ptr: std::ptr::null_mut(),
                width: 0,
                height: 0,
                stride: 0,
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsIoBufferMeta {
        pub wi: usize,
        pub ri: usize,
        pub pos: u64,
        pub closed: bool,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WuffsIoBuffer {
        pub data: WuffsSliceU8,
        pub meta: WuffsIoBufferMeta,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsRectIeU32 {
        pub min_incl_x: u32,
        pub min_incl_y: u32,
        pub max_excl_x: u32,
        pub max_excl_y: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsRangeIiU64 {
        pub min_incl: u64,
        pub max_incl: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsPixelConfig {
        pub pixfmt: u32,
        pub pixsub: u32,
        pub width: u32,
        pub height: u32,
    }

    impl WuffsPixelConfig {
        pub fn set(&mut self, pixfmt: u32, pixsub: u32, width: u32, height: u32) {
            if pixfmt != 0 {
                self.pixfmt = pixfmt;
                self.pixsub = pixsub;
                self.width = width;
                self.height = height;
            } else {
                *self = Self::default();
            }
        }

        pub fn is_planar(&self) -> bool {
            ((self.pixfmt >> 16) & 0x03) != 0
        }

        pub fn is_indexed(&self) -> bool {
            ((self.pixfmt >> 18) & 0x01) != 0
        }

        pub fn bits_per_pixel(&self) -> u32 {
            if self.is_planar() {
                return 0;
            }
            BITS_PER_CHANNEL[(0x0F & (self.pixfmt >> 0)) as usize]
                + BITS_PER_CHANNEL[(0x0F & (self.pixfmt >> 4)) as usize]
                + BITS_PER_CHANNEL[(0x0F & (self.pixfmt >> 8)) as usize]
                + BITS_PER_CHANNEL[(0x0F & (self.pixfmt >> 12)) as usize]
        }

        pub fn pixbuf_len(&self) -> u64 {
            if self.pixfmt == 0 || self.is_planar() {
                return 0;
            }
            let bpp = self.bits_per_pixel();
            if bpp == 0 || (bpp % 8) != 0 {
                return 0;
            }
            let bytes_per_pixel = (bpp / 8) as u64;
            let Some(mut n) = (self.width as u64)
                .checked_mul(self.height as u64)
                .and_then(|wh| wh.checked_mul(bytes_per_pixel))
            else {
                return 0;
            };
            if self.is_indexed() {
                let Some(total) =
                    n.checked_add(WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH as u64)
                else {
                    return 0;
                };
                n = total;
            }
            n
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsImageConfig {
        pub pixcfg: WuffsPixelConfig,
        pub first_frame_io_position: u64,
        pub first_frame_is_opaque: bool,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsFrameConfig {
        pub bounds: WuffsRectIeU32,
        pub duration: i64,
        pub index: u64,
        pub io_position: u64,
        pub disposal: u8,
        pub opaque_within_bounds: bool,
        pub overwrite_instead_of_blend: bool,
        pub background_color: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WuffsPixelBuffer {
        pub pixcfg: WuffsPixelConfig,
        pub planes: [WuffsTableU8; 4],
    }

    impl WuffsPixelBuffer {
        pub fn set_from_table(&mut self, pixcfg: &WuffsPixelConfig, table: WuffsTableU8) -> bool {
            *self = Self::default();
            if pixcfg.is_indexed() || pixcfg.is_planar() {
                return false;
            }
            let bpp = pixcfg.bits_per_pixel();
            if bpp == 0 || (bpp % 8) != 0 {
                return false;
            }
            let width_in_bytes = (pixcfg.width as u64) * ((bpp / 8) as u64);
            if width_in_bytes > table.width as u64 || (pixcfg.height as usize) > table.height {
                return false;
            }
            self.pixcfg = *pixcfg;
            self.planes[0] = table;
            true
        }

        pub fn set_from_slice(
            &mut self,
            pixcfg: &WuffsPixelConfig,
            mut ptr: *mut u8,
            mut len: usize,
        ) -> bool {
            *self = Self::default();
            if pixcfg.is_planar() {
                return false;
            }
            let bpp = pixcfg.bits_per_pixel();
            if bpp == 0 || (bpp % 8) != 0 {
                return false;
            }
            let bytes_per_pixel = (bpp / 8) as u64;
            if pixcfg.is_indexed() {
                if len < WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH {
                    return false;
                }
                self.planes[WUFFS_BASE__PIXEL_FORMAT__INDEXED__COLOR_PLANE] = WuffsTableU8 {
                    ptr,
                    width: WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH,
                    height: 1,
                    stride: WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH,
                };
                ptr = unsafe { ptr.add(WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH) };
                len -= WUFFS_BASE__PIXEL_FORMAT__INDEXED__PALETTE_BYTE_LENGTH;
            }
            let Some(wh) = (pixcfg.width as u64)
                .checked_mul(pixcfg.height as u64)
                .and_then(|v| v.checked_mul(bytes_per_pixel))
            else {
                return false;
            };
            let Some(width_bytes) = (pixcfg.width as usize).checked_mul(bytes_per_pixel as usize)
            else {
                return false;
            };
            if wh > len as u64 {
                return false;
            }
            self.pixcfg = *pixcfg;
            self.planes[0] = WuffsTableU8 {
                ptr,
                width: width_bytes,
                height: pixcfg.height as usize,
                stride: width_bytes,
            };
            true
        }
    }

    // Compile-time ABI layout verification against `third_party/externals/wuffs/release/c/wuffs-v0.3.c`.
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(std::mem::size_of::<WuffsStatus>() == 8);
        assert!(std::mem::size_of::<WuffsEmptyStruct>() == 1);
        assert!(std::mem::size_of::<WuffsSliceU8>() == 16);
        assert!(std::mem::size_of::<WuffsTableU8>() == 32);
        assert!(std::mem::size_of::<WuffsIoBufferMeta>() == 32);
        assert!(std::mem::size_of::<WuffsIoBuffer>() == 48);
        assert!(std::mem::size_of::<WuffsRectIeU32>() == 16);
        assert!(std::mem::size_of::<WuffsRangeIiU64>() == 16);
        assert!(std::mem::size_of::<WuffsPixelConfig>() == 16);
        assert!(std::mem::size_of::<WuffsImageConfig>() == 32);
        assert!(std::mem::size_of::<WuffsFrameConfig>() == 48);
        assert!(std::mem::size_of::<WuffsPixelBuffer>() == 144);
    };

    extern "C" {
        pub static wuffs_base__note__end_of_data: c_char;
        pub static wuffs_base__suspension__short_read: c_char;

        pub fn sizeof__wuffs_gif__decoder() -> usize;
        pub fn wuffs_gif__decoder__initialize(
            self_: *mut c_void,
            sizeof_star_self: usize,
            wuffs_version: u64,
            options: u32,
        ) -> WuffsStatus;
        pub fn wuffs_gif__decoder__set_quirk_enabled(
            self_: *mut c_void,
            a_quirk: u32,
            a_enabled: bool,
        ) -> WuffsEmptyStruct;
        pub fn wuffs_gif__decoder__decode_image_config(
            self_: *mut c_void,
            a_dst: *mut WuffsImageConfig,
            a_src: *mut WuffsIoBuffer,
        ) -> WuffsStatus;
        pub fn wuffs_gif__decoder__num_animation_loops(self_: *const c_void) -> u32;
        pub fn wuffs_gif__decoder__num_decoded_frames(self_: *const c_void) -> u64;
        pub fn wuffs_gif__decoder__frame_dirty_rect(self_: *const c_void) -> WuffsRectIeU32;
        pub fn wuffs_gif__decoder__workbuf_len(self_: *const c_void) -> WuffsRangeIiU64;
        pub fn wuffs_gif__decoder__restart_frame(
            self_: *mut c_void,
            a_index: u64,
            a_io_position: u64,
        ) -> WuffsStatus;
        pub fn wuffs_gif__decoder__decode_frame_config(
            self_: *mut c_void,
            a_dst: *mut WuffsFrameConfig,
            a_src: *mut WuffsIoBuffer,
        ) -> WuffsStatus;
        pub fn wuffs_gif__decoder__decode_frame(
            self_: *mut c_void,
            a_dst: *mut WuffsPixelBuffer,
            a_src: *mut WuffsIoBuffer,
            a_blend: u8,
            a_workbuf: WuffsSliceU8,
            a_opts: *mut c_void,
        ) -> WuffsStatus;
    }

    pub unsafe fn classify_status(repr: *const c_char) -> super::WuffsStatusKind {
        if repr.is_null() {
            super::WuffsStatusKind::Ok
        } else if repr == (&wuffs_base__suspension__short_read as *const c_char) {
            super::WuffsStatusKind::ShortRead
        } else if repr == (&wuffs_base__note__end_of_data as *const c_char) {
            super::WuffsStatusKind::EndOfData
        } else {
            super::WuffsStatusKind::Error
        }
    }

    pub unsafe fn status_is_complete(repr: *const c_char) -> bool {
        if repr.is_null() {
            return true;
        }
        let c = *repr as u8;
        c != b'$' && c != b'#'
    }
}

// ============================================================================
// Public C ABI types emitted into `src/rust_bridge/gen/skia_rs_codec_gif.h`
// ============================================================================

pub type SkiaRsGifReadFn =
    Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void, buf: *mut u8, len: usize) -> usize>;
pub type SkiaRsGifSeekFn =
    Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void, pos: usize) -> bool>;
pub type SkiaRsGifRewindFn = Option<unsafe extern "C" fn(ctx: *mut std::ffi::c_void) -> bool>;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsGifStreamOps {
    pub ctx: *mut std::ffi::c_void,
    pub read_fn: SkiaRsGifReadFn,
    pub seek_fn: SkiaRsGifSeekFn,
    pub rewind_fn: SkiaRsGifRewindFn,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsGifHeaderInfo {
    pub result: i32,
    pub width: i32,
    pub height: i32,
    pub color: i32,
    pub alpha: i32,
    pub bits_per_component: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsGifFrameDesc {
    pub frame_id: i32,
    pub reported_alpha: i32,
    pub has_alpha: bool,
    pub required_frame: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub disposal_method: i32,
    pub duration_ms: i32,
    pub blend: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsGifFrameInfoOut {
    pub required_frame: i32,
    pub duration: i32,
    pub fully_received: bool,
    pub alpha_type: i32,
    pub has_alpha_within_bounds: bool,
    pub disposal_method: i32,
    pub blend: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsGifTwoPassOut {
    pub result: i32,
    pub should_fill_dst: bool,
    pub should_draw: bool,
    pub should_release_two_pass: bool,
    pub src_ptr: *const u8,
    pub src_stride: usize,
    pub dirty_width: i32,
    pub dirty_height: i32,
    pub translate_x: i32,
    pub translate_y: i32,
    pub src_alpha_type: i32,
    pub use_blend_src: bool,
}

pub struct SkiaRsGifDecoder {
    #[cfg(feature = "wuffs")]
    state: GifCodecState,
    #[cfg(feature = "wuffs")]
    decoder_mem: Vec<u64>,
    #[cfg(feature = "wuffs")]
    decoder_size: usize,
    #[cfg(feature = "wuffs")]
    init_flags: u32,
    #[cfg(feature = "wuffs")]
    n32_ct: i32,
    #[cfg(feature = "wuffs")]
    workbuf: Vec<u8>,
    #[cfg(feature = "wuffs")]
    io_storage: Box<[u8; 4096]>,
    #[cfg(feature = "wuffs")]
    io_buf: wuffs_c::WuffsIoBuffer,
    #[cfg(feature = "wuffs")]
    pixel_config: wuffs_c::WuffsPixelConfig,
    #[cfg(feature = "wuffs")]
    frame_config: wuffs_c::WuffsFrameConfig,
    #[cfg(feature = "wuffs")]
    pixel_buffer: wuffs_c::WuffsPixelBuffer,
    #[cfg(feature = "wuffs")]
    two_pass_pixbuf: Vec<u8>,
    #[cfg(feature = "wuffs")]
    added_frames: Vec<SkiaRsGifFrameDesc>,
    #[cfg(not(feature = "wuffs"))]
    _unused: u8,
}

#[cfg(feature = "wuffs")]
impl SkiaRsGifDecoder {
    #[inline]
    fn dec_ptr(&mut self) -> *mut std::ffi::c_void {
        self.decoder_mem.as_mut_ptr().cast()
    }

    #[inline]
    fn dec_const_ptr(&self) -> *const std::ffi::c_void {
        self.decoder_mem.as_ptr().cast()
    }

    #[inline]
    fn to_rs_meta(m: &wuffs_c::WuffsIoBufferMeta) -> IoBufferMeta {
        IoBufferMeta {
            wi: m.wi,
            ri: m.ri,
            pos: m.pos,
            closed: m.closed,
        }
    }

    #[inline]
    fn from_rs_meta(src: IoBufferMeta, dst: &mut wuffs_c::WuffsIoBufferMeta) {
        dst.wi = src.wi;
        dst.ri = src.ri;
        dst.pos = src.pos;
        dst.closed = src.closed;
    }

    unsafe fn fill_buffer(&mut self, stream: &SkiaRsGifStreamOps) -> bool {
        let Some(read_fn) = stream.read_fn else {
            return false;
        };
        let mut meta = Self::to_rs_meta(&self.io_buf.meta);
        let compact = io_buf::compact_io_buffer_meta(&mut meta);
        if compact.len > 0 {
            self.io_storage
                .copy_within(compact.src_offset..compact.src_offset + compact.len, 0);
        }
        let avail = self.io_storage.len().saturating_sub(meta.wi);
        let num_read = read_fn(stream.ctx, self.io_storage.as_mut_ptr().add(meta.wi), avail);
        let got = meta.on_bytes_read(num_read);
        Self::from_rs_meta(meta, &mut self.io_buf.meta);
        got
    }

    unsafe fn seek_buffer(&mut self, stream: &SkiaRsGifStreamOps, target_pos: u64) -> bool {
        let mut meta = Self::to_rs_meta(&self.io_buf.meta);
        let plan = io_buf::plan_seek_buffer(&mut meta, target_pos);
        if plan.action == SeekBufferAction::HitBuffer as i32 {
            Self::from_rs_meta(meta, &mut self.io_buf.meta);
            return true;
        }
        if plan.action != SeekBufferAction::NeedStreamSeek as i32 {
            return false;
        }
        let Some(seek_fn) = stream.seek_fn else {
            return false;
        };
        if !seek_fn(stream.ctx, plan.stream_offset) {
            return false;
        }
        io_buf::apply_stream_seek_success(&mut meta, target_pos);
        Self::from_rs_meta(meta, &mut self.io_buf.meta);
        true
    }

    unsafe fn reset_and_decode_image_config(
        &mut self,
        stream: &SkiaRsGifStreamOps,
        imgcfg: Option<&mut wuffs_c::WuffsImageConfig>,
    ) -> CodecResult {
        let st = wuffs_c::wuffs_gif__decoder__initialize(
            self.dec_ptr(),
            self.decoder_size,
            wuffs_c::WUFFS_VERSION,
            self.init_flags,
        );
        if !st.repr.is_null() {
            return CodecResult::InternalError;
        }
        wuffs_c::wuffs_gif__decoder__set_quirk_enabled(
            self.dec_ptr(),
            wuffs_c::WUFFS_GIF__QUIRK_IGNORE_TOO_MUCH_PIXEL_DATA,
            true,
        );
        let imgcfg_ptr = match imgcfg {
            Some(ref c) => (*c as *const wuffs_c::WuffsImageConfig).cast_mut(),
            None => std::ptr::null_mut(),
        };
        loop {
            let st = wuffs_c::wuffs_gif__decoder__decode_image_config(
                self.dec_ptr(),
                imgcfg_ptr,
                &mut self.io_buf,
            );
            let kind = wuffs_c::classify_status(st.repr);
            if kind == WuffsStatusKind::Ok {
                break;
            }
            if kind == WuffsStatusKind::ShortRead {
                if self.fill_buffer(stream) {
                    continue;
                }
                return format::map_wuffs_decode_status(kind);
            }
            return format::map_wuffs_decode_status(kind);
        }
        let Some(ct) = ColorType::from_i32(self.n32_ct) else {
            return CodecResult::InternalError;
        };
        let pixfmt = match format::n32_color_type_to_wuffs_pixfmt(ct) {
            Ok(pf) => pf,
            Err(e) => return e,
        };
        if let Some(cfg) = imgcfg {
            let w = cfg.pixcfg.width;
            let h = cfg.pixcfg.height;
            cfg.pixcfg
                .set(pixfmt, wuffs_c::WUFFS_BASE__PIXEL_SUBSAMPLING__NONE, w, h);
        }
        CodecResult::Success
    }

    unsafe fn reset_decoder(&mut self, stream: &SkiaRsGifStreamOps) -> CodecResult {
        let Some(rewind_fn) = stream.rewind_fn else {
            return CodecResult::InternalError;
        };
        if !rewind_fn(stream.ctx) {
            return CodecResult::InternalError;
        }
        self.io_buf.meta = wuffs_c::WuffsIoBufferMeta::default();
        let res = self.reset_and_decode_image_config(stream, None);
        self.state.on_reset_decoder_result(res)
    }

    unsafe fn seek_frame(&mut self, stream: &SkiaRsGifStreamOps, frame_index: i32) -> CodecResult {
        if self.state.decoder_is_suspended() {
            let res = self.reset_decoder(stream);
            if res != CodecResult::Success {
                return res;
            }
        }
        let pos = match self.state.resolve_frame_io_position(frame_index) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if !self.seek_buffer(stream, pos) {
            return CodecResult::InternalError;
        }
        let reader_pos = self.io_buf.meta.pos.wrapping_add(self.io_buf.meta.ri as u64);
        let st = wuffs_c::wuffs_gif__decoder__restart_frame(
            self.dec_ptr(),
            frame_index as u64,
            reader_pos,
        );
        if !st.repr.is_null() {
            return CodecResult::InternalError;
        }
        CodecResult::Success
    }

    unsafe fn decode_frame_config(&mut self, stream: &SkiaRsGifStreamOps) -> WuffsStatusKind {
        loop {
            let st = wuffs_c::wuffs_gif__decoder__decode_frame_config(
                self.dec_ptr(),
                &mut self.frame_config,
                &mut self.io_buf,
            );
            let kind = wuffs_c::classify_status(st.repr);
            if kind == WuffsStatusKind::ShortRead && self.fill_buffer(stream) {
                continue;
            }
            let num_frames = wuffs_c::wuffs_gif__decoder__num_decoded_frames(self.dec_const_ptr());
            self.state
                .on_decode_step_finished(wuffs_c::status_is_complete(st.repr), num_frames);
            return kind;
        }
    }

    unsafe fn decode_frame(&mut self, stream: &SkiaRsGifStreamOps) -> WuffsStatusKind {
        let blend = self.state.incr_dec_pixel_blend() as u8;
        loop {
            let wb = wuffs_c::WuffsSliceU8 {
                ptr: if self.workbuf.is_empty() {
                    std::ptr::null_mut()
                } else {
                    self.workbuf.as_mut_ptr()
                },
                len: self.workbuf.len(),
            };
            let st = wuffs_c::wuffs_gif__decoder__decode_frame(
                self.dec_ptr(),
                &mut self.pixel_buffer,
                &mut self.io_buf,
                blend,
                wb,
                std::ptr::null_mut(),
            );
            let kind = wuffs_c::classify_status(st.repr);
            if kind == WuffsStatusKind::ShortRead && self.fill_buffer(stream) {
                continue;
            }
            let num_frames = wuffs_c::wuffs_gif__decoder__num_decoded_frames(self.dec_const_ptr());
            self.state
                .on_decode_step_finished(wuffs_c::status_is_complete(st.repr), num_frames);
            return kind;
        }
    }
}

// ============================================================================
// Public C ABI Functions
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_is_gif(buf: *const u8, len: usize) -> bool {
    if buf.is_null() || len == 0 {
        return false;
    }
    types::is_gif(std::slice::from_raw_parts(buf, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_gif_should_copy_stream_to_memory(
    selection_policy: i32,
    can_seek: bool,
) -> bool {
    let policy =
        SelectionPolicy::from_i32(selection_policy).unwrap_or(SelectionPolicy::PreferAnimation);
    format::should_copy_stream_to_memory(policy, can_seek)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_scaled_dimensions(
    codec_w: i32,
    codec_h: i32,
    desired_scale: f32,
    out_w: *mut i32,
    out_h: *mut i32,
) {
    if out_w.is_null() || out_h.is_null() {
        return;
    }
    let scaled = format::scaled_dimensions(
        ISize {
            width: codec_w,
            height: codec_h,
        },
        desired_scale,
    );
    *out_w = scaled.width;
    *out_h = scaled.height;
}

#[no_mangle]
pub extern "C" fn skia_rs_gif_dimensions_supported(
    codec_w: i32,
    codec_h: i32,
    req_w: i32,
    req_h: i32,
) -> bool {
    format::dimensions_supported(
        ISize {
            width: codec_w,
            height: codec_h,
        },
        ISize {
            width: req_w,
            height: req_h,
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_create(
    n32_ct: i32,
    can_seek: bool,
    init_flags: u32,
    stream: SkiaRsGifStreamOps,
    out_hdr: *mut SkiaRsGifHeaderInfo,
) -> *mut SkiaRsGifDecoder {
    if out_hdr.is_null() {
        return std::ptr::null_mut();
    }
    *out_hdr = SkiaRsGifHeaderInfo {
        result: CodecResult::InternalError as i32,
        ..Default::default()
    };
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = (n32_ct, can_seek, init_flags, stream);
        (*out_hdr).result = CodecResult::Unimplemented as i32;
        std::ptr::null_mut()
    }
    #[cfg(feature = "wuffs")]
    {
        let dec_size = wuffs_c::sizeof__wuffs_gif__decoder();
        let dec_words = dec_size.div_ceil(8);
        let mut io_storage = Box::new([0u8; 4096]);
        let io_buf = wuffs_c::WuffsIoBuffer {
            data: wuffs_c::WuffsSliceU8 {
                ptr: io_storage.as_mut_ptr(),
                len: io_storage.len(),
            },
            meta: wuffs_c::WuffsIoBufferMeta::default(),
        };
        let mut dec = Box::new(SkiaRsGifDecoder {
            state: GifCodecState::new(0, 0, can_seek, 0),
            decoder_mem: vec![0u64; dec_words],
            decoder_size: dec_size,
            init_flags,
            n32_ct,
            workbuf: Vec::new(),
            io_storage,
            io_buf,
            pixel_config: wuffs_c::WuffsPixelConfig::default(),
            frame_config: wuffs_c::WuffsFrameConfig::default(),
            pixel_buffer: wuffs_c::WuffsPixelBuffer::default(),
            two_pass_pixbuf: Vec::new(),
            added_frames: Vec::new(),
        });

        let mut imgcfg = wuffs_c::WuffsImageConfig::default();
        let res = dec.reset_and_decode_image_config(&stream, Some(&mut imgcfg));
        if res != CodecResult::Success {
            (*out_hdr).result = res as i32;
            return std::ptr::null_mut();
        }

        let info = match format::classify_encoded_info(
            imgcfg.pixcfg.width,
            imgcfg.pixcfg.height,
            imgcfg.pixcfg.pixfmt,
            imgcfg.first_frame_is_opaque,
        ) {
            Ok(i) => i,
            Err(e) => {
                (*out_hdr).result = e as i32;
                return std::ptr::null_mut();
            }
        };

        let wb_range = wuffs_c::wuffs_gif__decoder__workbuf_len(dec.dec_const_ptr());
        let wb_len = match format::validate_buffer_len(wb_range.max_incl) {
            Ok(n) => n,
            Err(e) => {
                (*out_hdr).result = e as i32;
                return std::ptr::null_mut();
            }
        };
        dec.workbuf = vec![0u8; wb_len];
        dec.pixel_config = imgcfg.pixcfg;
        dec.state = GifCodecState::new(
            info.width,
            info.height,
            can_seek,
            imgcfg.first_frame_io_position,
        );

        *out_hdr = SkiaRsGifHeaderInfo {
            result: CodecResult::Success as i32,
            width: info.width,
            height: info.height,
            color: info.color,
            alpha: info.alpha,
            bits_per_component: info.bits_per_component,
        };
        Box::into_raw(dec)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_free(dec: *mut SkiaRsGifDecoder) {
    if !dec.is_null() {
        drop(Box::from_raw(dec));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_repetition_count(
    dec: *const SkiaRsGifDecoder,
) -> i32 {
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = dec;
        0
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() {
            return 0;
        }
        let loops = wuffs_c::wuffs_gif__decoder__num_animation_loops((*dec).dec_const_ptr());
        format::wuffs_loops_to_repetition_count(loops)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_is_animated(dec: *const SkiaRsGifDecoder) -> i32 {
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = dec;
        IsAnimated::Unknown as i32
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() {
            return IsAnimated::Unknown as i32;
        }
        (*dec).state.is_animated() as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_get_frame_info(
    dec: *const SkiaRsGifDecoder,
    index: i32,
    out_info: *mut SkiaRsGifFrameInfoOut,
) -> bool {
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = (dec, index, out_info);
        false
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() {
            return false;
        }
        let Some(f) = (*dec).state.get_frame_info(index) else {
            return false;
        };
        if !out_info.is_null() {
            *out_info = SkiaRsGifFrameInfoOut {
                required_frame: f.required_frame,
                duration: f.duration,
                fully_received: f.fully_received,
                alpha_type: f.alpha_type,
                has_alpha_within_bounds: f.has_alpha_within_bounds,
                disposal_method: f.disposal_method,
                blend: f.blend,
                left: f.frame_rect.left,
                top: f.frame_rect.top,
                right: f.frame_rect.right,
                bottom: f.frame_rect.bottom,
            };
        }
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_get_frame_count(
    dec: *mut SkiaRsGifDecoder,
    stream: SkiaRsGifStreamOps,
    out_added_ptr: *mut *const SkiaRsGifFrameDesc,
    out_added_count: *mut usize,
) -> i32 {
    if !out_added_ptr.is_null() {
        *out_added_ptr = std::ptr::null();
    }
    if !out_added_count.is_null() {
        *out_added_count = 0;
    }
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = (dec, stream);
        0
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() {
            return 0;
        }
        let d = &mut *dec;
        let plan = d.state.plan_get_frame_count();
        if !plan.need_scan {
            return plan.immediate_count;
        }
        d.added_frames.clear();
        if d.seek_frame(&stream, plan.start_index) == CodecResult::Success {
            let mut completed_loop = true;
            for i in plan.start_index..i32::MAX {
                let kind = d.decode_frame_config(&stream);
                let fc = if kind == WuffsStatusKind::Ok {
                    WuffsFrameConfigInput {
                        index: d.frame_config.index,
                        io_position: d.frame_config.io_position,
                        bounds: WuffsRectU32 {
                            min_incl_x: d.frame_config.bounds.min_incl_x,
                            min_incl_y: d.frame_config.bounds.min_incl_y,
                            max_excl_x: d.frame_config.bounds.max_excl_x,
                            max_excl_y: d.frame_config.bounds.max_excl_y,
                        },
                        duration_flicks: d.frame_config.duration,
                        disposal: d.frame_config.disposal,
                        opaque_within_bounds: d.frame_config.opaque_within_bounds,
                        overwrite_instead_of_blend: d.frame_config.overwrite_instead_of_blend,
                    }
                } else {
                    WuffsFrameConfigInput::default()
                };
                let step = d.state.on_frame_count_step(i, kind, fc);
                if step.action == FrameCountStepAction::AppendedFrame as i32 {
                    let f = step.appended_frame;
                    d.added_frames.push(SkiaRsGifFrameDesc {
                        frame_id: f.frame_id,
                        reported_alpha: f.reported_alpha,
                        has_alpha: f.has_alpha,
                        required_frame: f.required_frame,
                        left: f.frame_rect.left,
                        top: f.frame_rect.top,
                        right: f.frame_rect.right,
                        bottom: f.frame_rect.bottom,
                        disposal_method: f.disposal_method,
                        duration_ms: f.duration_ms,
                        blend: f.blend,
                    });
                } else if step.action != FrameCountStepAction::Continue as i32 {
                    completed_loop = false;
                    break;
                }
            }
            if completed_loop {
                d.state.mark_frames_complete();
            }
        }
        let num_frames = wuffs_c::wuffs_gif__decoder__num_decoded_frames(d.dec_const_ptr());
        d.state.update_num_fully_received_frames(num_frames);
        if !out_added_ptr.is_null() && !d.added_frames.is_empty() {
            *out_added_ptr = d.added_frames.as_ptr();
        }
        if !out_added_count.is_null() {
            *out_added_count = d.added_frames.len();
        }
        d.state.frame_count()
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_gif_decoder_start_incremental(
    dec: *mut SkiaRsGifDecoder,
    stream: SkiaRsGifStreamOps,
    dst: *mut u8,
    row_bytes: usize,
    dst_ct: i32,
    dst_w: i32,
    dst_h: i32,
    has_color_profile: bool,
    frame_index: i32,
    has_subset: bool,
    out_should_fill_dst: *mut bool,
) -> i32 {
    if !out_should_fill_dst.is_null() {
        *out_should_fill_dst = false;
    }
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = (
            dec,
            stream,
            dst,
            row_bytes,
            dst_ct,
            dst_w,
            dst_h,
            has_color_profile,
            frame_index,
            has_subset,
        );
        CodecResult::Unimplemented as i32
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() {
            return CodecResult::InternalError as i32;
        }
        let valid = GifCodecState::validate_start_incremental_decode(!dst.is_null(), has_subset);
        if valid != CodecResult::Success {
            return valid as i32;
        }
        let d = &mut *dec;
        let seek_res = d.seek_frame(&stream, frame_index);
        if seek_res != CodecResult::Success {
            return seek_res as i32;
        }
        let fc_kind = d.decode_frame_config(&stream);
        if fc_kind != WuffsStatusKind::Ok {
            return format::map_wuffs_decode_status(fc_kind) as i32;
        }

        let ct = ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown);
        let plan = d.state.begin_start_incremental_decode(
            ct,
            ISize {
                width: dst_w,
                height: dst_h,
            },
            has_color_profile,
            frame_index,
        );
        if plan.one_pass {
            let mut pixcfg = wuffs_c::WuffsPixelConfig::default();
            pixcfg.set(
                plan.one_pass_pixel_format,
                wuffs_c::WUFFS_BASE__PIXEL_SUBSAMPLING__NONE,
                dst_w as u32,
                dst_h as u32,
            );
            let table = wuffs_c::WuffsTableU8 {
                ptr: dst,
                width: plan.one_pass_table_width_bytes,
                height: dst_h as usize,
                stride: row_bytes,
            };
            if !d.pixel_buffer.set_from_table(&pixcfg, table) {
                return CodecResult::InternalError as i32;
            }
            if !out_should_fill_dst.is_null() {
                *out_should_fill_dst = plan.one_pass_should_fill_dst;
            }
        } else {
            let mut already_zeroed = false;
            if d.two_pass_pixbuf.is_empty() {
                let len = match format::validate_buffer_len(d.pixel_config.pixbuf_len()) {
                    Ok(n) => n,
                    Err(_) => return CodecResult::InternalError as i32,
                };
                d.two_pass_pixbuf = vec![0u8; len];
                already_zeroed = true;
            }
            if !d.pixel_buffer.set_from_slice(
                &d.pixel_config,
                d.two_pass_pixbuf.as_mut_ptr(),
                d.two_pass_pixbuf.len(),
            ) {
                return CodecResult::InternalError as i32;
            }
            if !already_zeroed {
                let p = d.pixel_buffer.planes[0];
                let clear = GifCodecState::plan_two_pass_clear(
                    d.pixel_config.bits_per_pixel(),
                    WuffsRectU32 {
                        min_incl_x: d.frame_config.bounds.min_incl_x,
                        min_incl_y: d.frame_config.bounds.min_incl_y,
                        max_excl_x: d.frame_config.bounds.max_excl_x,
                        max_excl_y: d.frame_config.bounds.max_excl_y,
                    },
                    p.width,
                    p.height,
                    p.stride,
                );
                if clear.result != CodecResult::Success as i32 {
                    return clear.result;
                }
                let mut ptr = p.ptr.add(clear.start_byte_offset);
                if clear.contiguous {
                    std::ptr::write_bytes(ptr, 0, clear.contiguous_byte_len);
                } else {
                    for _ in 0..clear.num_rows {
                        std::ptr::write_bytes(ptr, 0, clear.row_byte_len);
                        ptr = ptr.add(p.stride);
                    }
                }
            }
        }

        d.state.commit_start_incremental_decode();
        CodecResult::Success as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_incremental_decode(
    dec: *mut SkiaRsGifDecoder,
    stream: SkiaRsGifStreamOps,
    frame_index: i32,
    encoded_info_opaque: bool,
    out: *mut SkiaRsGifTwoPassOut,
) -> i32 {
    if !out.is_null() {
        *out = SkiaRsGifTwoPassOut {
            result: CodecResult::InternalError as i32,
            ..Default::default()
        };
    }
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = (dec, stream, frame_index, encoded_info_opaque);
        CodecResult::Unimplemented as i32
    }
    #[cfg(feature = "wuffs")]
    {
        if dec.is_null() || out.is_null() {
            return CodecResult::InternalError as i32;
        }
        let d = &mut *dec;
        let active = d.state.check_incremental_decode_active();
        if active != CodecResult::Success {
            (*out).result = active as i32;
            return active as i32;
        }
        let kind = d.decode_frame(&stream);
        let result = if d.state.incr_dec_one_pass() {
            let r = format::map_wuffs_decode_status(kind);
            (*out).result = r as i32;
            r
        } else {
            let p = d.pixel_buffer.planes[0];
            let dirty = wuffs_c::wuffs_gif__decoder__frame_dirty_rect(d.dec_const_ptr());
            let plan = d.state.plan_incremental_decode_two_pass(
                kind,
                frame_index,
                encoded_info_opaque,
                d.pixel_buffer.pixcfg.bits_per_pixel(),
                WuffsRectU32 {
                    min_incl_x: d.frame_config.bounds.min_incl_x,
                    min_incl_y: d.frame_config.bounds.min_incl_y,
                    max_excl_x: d.frame_config.bounds.max_excl_x,
                    max_excl_y: d.frame_config.bounds.max_excl_y,
                },
                WuffsRectU32 {
                    min_incl_x: dirty.min_incl_x,
                    min_incl_y: dirty.min_incl_y,
                    max_excl_x: dirty.max_excl_x,
                    max_excl_y: dirty.max_excl_y,
                },
                p.width,
                p.height,
                p.stride,
            );
            let r = CodecResult::from_i32(plan.result).unwrap_or(CodecResult::InternalError);
            *out = SkiaRsGifTwoPassOut {
                result: plan.result,
                should_fill_dst: !plan.early_return && plan.should_fill_dst,
                should_draw: !plan.early_return && plan.should_draw,
                should_release_two_pass: !plan.early_return && plan.should_release_two_pass_pixbuf,
                src_ptr: if !plan.early_return && plan.should_draw {
                    p.ptr.add(plan.src_byte_offset) as *const u8
                } else {
                    std::ptr::null()
                },
                src_stride: p.stride,
                dirty_width: plan.dirty_width,
                dirty_height: plan.dirty_height,
                translate_x: plan.translate_x,
                translate_y: plan.translate_y,
                src_alpha_type: plan.src_alpha_type,
                use_blend_src: plan.use_blend_src,
            };
            r
        };
        d.state.finish_incremental_decode(result);
        result as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gif_decoder_release_two_pass(dec: *mut SkiaRsGifDecoder) {
    #[cfg(not(feature = "wuffs"))]
    {
        let _ = dec;
    }
    #[cfg(feature = "wuffs")]
    if !dec.is_null() {
        (*dec).two_pass_pixbuf.clear();
        (*dec).two_pass_pixbuf.shrink_to_fit();
    }
}
