#![forbid(unsafe_code)]

//! Port of `src/text/gpu/SkChromeRemoteGlyphCache.cpp`.
//!
//! Implements the remote glyph cache server tracking state machine, analysis
//! canvas `SubRunControl` defaults, client typeface-ID translation table, and
//! strict wire-protocol deserialization validation & `ReadFailureData` reporting.

use crate::sub_run_control::SubRunControlParams;
use std::collections::{HashMap, HashSet};

/// Matches `SkStrikeServerImpl::kMaxEntriesInDescriptorMap`.
pub const DEFAULT_MAX_ENTRIES_IN_DESCRIPTOR_MAP: usize = 2000;

/// Matches `kMinDistanceFieldFontSize` in `SkStrikeServer::makeAnalysisCanvas`.
pub const ANALYSIS_CANVAS_MIN_DF_FONT_SIZE: f32 = 18.0;

/// Platform-specific `kGlyphsAsPathsFontSize` values in `SkStrikeServer::makeAnalysisCanvas`.
pub const GLYPHS_AS_PATHS_FONT_SIZE_ANDROID: f32 = 384.0;
pub const GLYPHS_AS_PATHS_FONT_SIZE_MAC: f32 = 256.0;
pub const GLYPHS_AS_PATHS_FONT_SIZE_DEFAULT: f32 = 324.0;

/// Target platform selector for `makeAnalysisCanvas` defaults.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RemoteCachePlatform {
    Default = 0,
    Android = 1,
    Mac = 2,
}

/// Computes the exact `SubRunControlParams` used by `SkStrikeServer::makeAnalysisCanvas`.
pub fn analysis_canvas_sub_run_control(
    platform: RemoteCachePlatform,
    dft_support: bool,
    use_device_independent_fonts: bool,
    dft_persp_support: bool,
) -> SubRunControlParams {
    let max_size = match platform {
        RemoteCachePlatform::Android => GLYPHS_AS_PATHS_FONT_SIZE_ANDROID,
        RemoteCachePlatform::Mac => GLYPHS_AS_PATHS_FONT_SIZE_MAC,
        RemoteCachePlatform::Default => GLYPHS_AS_PATHS_FONT_SIZE_DEFAULT,
    };
    SubRunControlParams::new(
        dft_support,
        use_device_independent_fonts,
        dft_persp_support,
        ANALYSIS_CANVAS_MIN_DF_FONT_SIZE,
        max_size,
        false,
        false,
    )
    .expect("valid default analysis canvas SDFT bounds")
}

/// Mirrors `SkStrikeClient::DiscardableHandleManager::ReadFailureData`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ReadFailureData {
    pub memory_size: usize,
    pub bytes_read: usize,
    pub typeface_size: u64,
    pub strike_count: u64,
    pub glyph_images_count: u64,
    pub glyph_paths_count: u64,
}

impl ReadFailureData {
    #[inline]
    pub const fn new(
        memory_size: usize,
        bytes_read: usize,
        cur_typeface: i32,
        cur_strike: i32,
    ) -> Self {
        Self {
            memory_size,
            bytes_read,
            typeface_size: cur_typeface as u64,
            strike_count: cur_strike as u64,
            glyph_images_count: 0,
            glyph_paths_count: 0,
        }
    }
}

/// Specific validation stage where `SkStrikeClientImpl::readStrikeData` can fail.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WireReadError {
    None = 0,
    InvalidTypefaceProto = 1,
    InvalidServerTypefaceId = 2,
    InvalidDiscardableHandleId = 3,
    InvalidServerDescriptor = 4,
    InvalidFontMetricsFlag = 5,
    InvalidFontMetrics = 6,
    MissingClientTypeface = 7,
    TranslateTypefaceIdFailed = 8,
    NewStrikeMissingFontMetrics = 9,
    MergeGlyphsFailed = 10,
}

/// State machine tracking `SkStrikeClientImpl::readStrikeData` progress and error reporting.
#[derive(Clone, Debug)]
pub struct StrikeDataReadState {
    memory_size: usize,
    cur_typeface: i32,
    cur_strike: i32,
    last_error: WireReadError,
}

impl StrikeDataReadState {
    #[inline]
    pub const fn new(memory_size: usize) -> Self {
        Self {
            memory_size,
            cur_typeface: 0,
            cur_strike: 0,
            last_error: WireReadError::None,
        }
    }

    #[inline]
    pub fn set_cur_typeface(&mut self, idx: i32) {
        self.cur_typeface = idx;
    }

    #[inline]
    pub fn set_cur_strike(&mut self, idx: i32) {
        self.cur_strike = idx;
    }

    #[inline]
    pub const fn cur_typeface(&self) -> i32 {
        self.cur_typeface
    }

    #[inline]
    pub const fn cur_strike(&self) -> i32 {
        self.cur_strike
    }

    #[inline]
    pub const fn last_error(&self) -> WireReadError {
        self.last_error
    }

    /// Validates a `uint32_t` field read from `SkReadBuffer`: fails if `value == 0 && !buf_valid`.
    #[inline]
    pub fn validate_u32_field(&mut self, value: u32, buf_valid: bool, err: WireReadError) -> bool {
        if value == 0 && !buf_valid {
            self.last_error = err;
            false
        } else {
            true
        }
    }

    /// Validates a `bool` field read from `SkReadBuffer`: fails if `!value && !buf_valid`.
    #[inline]
    pub fn validate_bool_field(
        &mut self,
        value: bool,
        buf_valid: bool,
        err: WireReadError,
    ) -> bool {
        if !value && !buf_valid {
            self.last_error = err;
            false
        } else {
            true
        }
    }

    /// Validates that when a strike does not yet exist on the client,
    /// `font_metrics_initialized` MUST be `false` (metrics must have been sent).
    #[inline]
    pub fn validate_new_strike_has_metrics(&mut self, font_metrics_initialized: bool) -> bool {
        if font_metrics_initialized {
            self.last_error = WireReadError::NewStrikeMissingFontMetrics;
            false
        } else {
            true
        }
    }

    #[inline]
    pub fn fail(&mut self, err: WireReadError, bytes_read: usize) -> ReadFailureData {
        self.last_error = err;
        ReadFailureData::new(
            self.memory_size,
            bytes_read,
            self.cur_typeface,
            self.cur_strike,
        )
    }
}

/// Validates a strike's wire header fields in one call, mirroring lines 678-709 of
/// `SkChromeRemoteGlyphCache.cpp`.
pub fn validate_strike_header_fields(
    state: &mut StrikeDataReadState,
    server_typeface_id: u32,
    after_tf_valid: bool,
    discardable_handle_id: u32,
    after_handle_valid: bool,
    has_server_descriptor: bool,
    font_metrics_initialized: bool,
    after_metrics_flag_valid: bool,
    has_font_metrics: bool,
    after_metrics_valid: bool,
) -> WireReadError {
    if !state.validate_u32_field(
        server_typeface_id,
        after_tf_valid,
        WireReadError::InvalidServerTypefaceId,
    ) {
        return WireReadError::InvalidServerTypefaceId;
    }
    if !state.validate_u32_field(
        discardable_handle_id,
        after_handle_valid,
        WireReadError::InvalidDiscardableHandleId,
    ) {
        return WireReadError::InvalidDiscardableHandleId;
    }
    if !has_server_descriptor {
        state.last_error = WireReadError::InvalidServerDescriptor;
        return WireReadError::InvalidServerDescriptor;
    }
    if !state.validate_bool_field(
        font_metrics_initialized,
        after_metrics_flag_valid,
        WireReadError::InvalidFontMetricsFlag,
    ) {
        return WireReadError::InvalidFontMetricsFlag;
    }
    if !font_metrics_initialized && (!has_font_metrics || !after_metrics_valid) {
        state.last_error = WireReadError::InvalidFontMetrics;
        return WireReadError::InvalidFontMetrics;
    }
    WireReadError::None
}

/// Safe Rust typeface-ID translation table for `SkStrikeClientImpl`.
/// Maps renderer (server) `SkTypefaceID` -> GPU (client) `SkTypefaceID`.
#[derive(Default, Debug)]
pub struct TypefaceIdTranslationMap {
    server_to_client: HashMap<u32, u32>,
}

impl TypefaceIdTranslationMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, server_id: u32, client_id: u32) {
        self.server_to_client.entry(server_id).or_insert(client_id);
    }

    #[inline]
    pub fn translate(&self, server_id: u32) -> Option<u32> {
        self.server_to_client.get(&server_id).copied()
    }

    #[inline]
    pub fn contains(&self, server_id: u32) -> bool {
        self.server_to_client.contains_key(&server_id)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.server_to_client.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.server_to_client.is_empty()
    }
}

/// Safe Rust server-side typeface & strike handle tracking state machine
/// mirroring `SkStrikeServerImpl` bookkeeping.
#[derive(Debug)]
pub struct StrikeServerTracker {
    cached_typefaces: HashSet<u32>,
    max_entries_in_descriptor_map: usize,
    strikes_to_send: HashSet<usize>,
}

impl Default for StrikeServerTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl StrikeServerTracker {
    pub fn new() -> Self {
        Self {
            cached_typefaces: HashSet::new(),
            max_entries_in_descriptor_map: DEFAULT_MAX_ENTRIES_IN_DESCRIPTOR_MAP,
            strikes_to_send: HashSet::new(),
        }
    }

    #[inline]
    pub fn set_max_entries(&mut self, count: usize) {
        self.max_entries_in_descriptor_map = count;
    }

    #[inline]
    pub fn max_entries(&self) -> usize {
        self.max_entries_in_descriptor_map
    }

    /// Registers a typeface ID; returns `true` if newly seen and must be serialized.
    pub fn register_typeface(&mut self, typeface_id: u32) -> bool {
        self.cached_typefaces.insert(typeface_id)
    }

    /// Marks a strike pointer token as pending serialization.
    pub fn mark_strike_to_send(&mut self, strike_token: usize) {
        self.strikes_to_send.insert(strike_token);
    }

    #[inline]
    pub fn is_strike_pending(&self, strike_token: usize) -> bool {
        self.strikes_to_send.contains(&strike_token)
    }

    pub fn clear_pending_strikes(&mut self) {
        self.strikes_to_send.clear();
    }

    #[inline]
    pub fn is_over_max_entries(&self, current_map_size: usize) -> bool {
        current_map_size > self.max_entries_in_descriptor_map
    }

    /// Mirrors `SkStrikeServerImpl::checkForDeletedEntries()` decision per entry:
    /// an entry should be erased iff `current_map_size > max_entries`,
    /// its discardable handle is deleted, and it is NOT currently queued to send.
    #[inline]
    pub fn should_evict_deleted_entry(
        &self,
        current_map_size: usize,
        strike_token: usize,
        handle_is_deleted: bool,
    ) -> bool {
        self.is_over_max_entries(current_map_size)
            && handle_is_deleted
            && !self.strikes_to_send.contains(&strike_token)
    }
}

/// Checks if `SkStrikeServerImpl::writeStrikeData` has anything to serialize.
#[inline]
pub const fn has_strike_data_to_write(
    strikes_with_pending_glyphs: usize,
    typefaces_to_send: usize,
) -> bool {
    strikes_with_pending_glyphs > 0 || typefaces_to_send > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_canvas_platform_defaults() {
        let def = analysis_canvas_sub_run_control(RemoteCachePlatform::Default, true, true, true);
        assert_eq!(def.min_distance_field_font_size, 18.0);
        assert_eq!(def.max_distance_field_font_size, 324.0);

        let mac = analysis_canvas_sub_run_control(RemoteCachePlatform::Mac, true, false, false);
        assert_eq!(mac.min_distance_field_font_size, 162.0);
        assert_eq!(mac.max_distance_field_font_size, 256.0);

        let and = analysis_canvas_sub_run_control(RemoteCachePlatform::Android, true, true, true);
        assert_eq!(and.max_distance_field_font_size, 384.0);
    }

    #[test]
    fn wire_validation_catches_every_malformed_field() {
        let mut st = StrikeDataReadState::new(64);
        st.set_cur_typeface(2);
        st.set_cur_strike(1);

        // Zero typeface ID with invalid buffer fails
        assert_eq!(
            validate_strike_header_fields(&mut st, 0, false, 1, true, true, false, true, true, true),
            WireReadError::InvalidServerTypefaceId
        );
        // Zero typeface ID with VALID buffer is allowed (looked up later)
        assert_eq!(
            validate_strike_header_fields(&mut st, 0, true, 1, true, true, false, true, true, true),
            WireReadError::None
        );
        // Missing descriptor fails
        assert_eq!(
            validate_strike_header_fields(&mut st, 5, true, 1, true, false, false, true, true, true),
            WireReadError::InvalidServerDescriptor
        );
        // Uninitialized metrics flag requires valid metrics
        assert_eq!(
            validate_strike_header_fields(&mut st, 5, true, 1, true, true, false, true, false, true),
            WireReadError::InvalidFontMetrics
        );
        // New strike cannot have fontMetricsInitialized == true
        assert!(!st.validate_new_strike_has_metrics(true));
        assert_eq!(st.last_error(), WireReadError::NewStrikeMissingFontMetrics);

        let failure = st.fail(WireReadError::MergeGlyphsFailed, 40);
        assert_eq!(failure.memory_size, 64);
        assert_eq!(failure.bytes_read, 40);
        assert_eq!(failure.typeface_size, 2);
        assert_eq!(failure.strike_count, 1);
    }

    #[test]
    fn server_tracker_eviction_and_typeface_dedup() {
        let mut tracker = StrikeServerTracker::new();
        tracker.set_max_entries(2);
        assert!(tracker.register_typeface(100));
        assert!(!tracker.register_typeface(100));

        tracker.mark_strike_to_send(0x1000);
        // Cannot evict while queued to send
        assert!(!tracker.should_evict_deleted_entry(3, 0x1000, true));
        // Can evict another deleted entry when over limit
        assert!(tracker.should_evict_deleted_entry(3, 0x2000, true));
        // Cannot evict if not deleted or within limit
        assert!(!tracker.should_evict_deleted_entry(3, 0x2000, false));
        assert!(!tracker.should_evict_deleted_entry(2, 0x2000, true));

        tracker.clear_pending_strikes();
        assert!(tracker.should_evict_deleted_entry(3, 0x1000, true));
    }

    #[test]
    fn typeface_translation_map() {
        let mut map = TypefaceIdTranslationMap::new();
        map.insert(10, 500);
        map.insert(10, 999); // first wins, matching addTypeface
        assert_eq!(map.translate(10), Some(500));
        assert_eq!(map.translate(11), None);
    }
}
