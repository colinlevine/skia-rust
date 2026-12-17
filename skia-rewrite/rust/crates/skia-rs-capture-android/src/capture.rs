//! Safe Rust implementation for Skia Capture (`src/capture/SkCapture.cpp`,
//! `src/capture/SkCaptureCanvas.cpp`, `src/capture/SkCaptureManager.cpp`).
//!
//! Provides:
//! - Binary `.capt` archive parser & serializer (native-endian `u32` fields matching
//!   `SkMemoryStream::readU32` / `SkDynamicMemoryWStream::write32`).
//! - Capture session metadata, asset index validation, and `(storage_id, content_id)` registry.
//! - `SkCaptureCanvas` capture-polling and snap state machine.
//! - `SkCaptureManager` toggle, deregistration, storage-ID filtering, and recording-insertion
//!   orchestration.

use std::collections::HashMap;

/// Four-byte tag helper matching `SkSetFourByteTag(a, b, c, d)`.
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

/// First magic tag `'skia'` (`0x736b6961`).
pub const CAPTURE_MAGIC_1: u32 = four_byte_tag(b's', b'k', b'i', b'a');
/// Second magic tag `'capt'` (`0x63617074`).
pub const CAPTURE_MAGIC_2: u32 = four_byte_tag(b'c', b'a', b'p', b't');
/// Current binary `.capt` format version (`SkCapture::kVersion == 0`).
pub const CAPTURE_VERSION: u32 = 0;

/// Placeholder content ID written by `SkCapture::serializeImageProc`.
pub const PLACEHOLDER_IMAGE_CONTENT_ID: i32 = -1;
/// Placeholder magenta bitmap size produced by `SkCapture::deserializeImageProc`.
pub const PLACEHOLDER_IMAGE_DIM: i32 = 5;

/// Header metadata matching `SkCapture::Metadata`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureMetadata {
    pub version: u32,
    pub num_assets: u32,
    pub num_recording_captures: u32,
}

impl CaptureMetadata {
    pub const fn empty() -> Self {
        Self {
            version: CAPTURE_VERSION,
            num_assets: 0,
            num_recording_captures: 0,
        }
    }
}

/// Byte slice span within a `.capt` buffer for a serialized `SkPicture` asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetByteSpan {
    pub offset: usize,
    pub len: usize,
}

/// Error returned while parsing a `.capt` binary archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureParseError {
    /// Input was empty or magic header could not be read / did not match `'skia' 'capt'`.
    InvalidMagic,
    /// Version field could not be read or did not match `CAPTURE_VERSION`.
    UnsupportedVersion(u32),
    /// Could not read asset count or recording capture count.
    TruncatedCounts,
    /// Could not read picture byte length for asset `index`.
    TruncatedAssetSize { index: u32 },
    /// Input ended before all bytes of asset `index` could be read.
    TruncatedAssetData { index: u32 },
    /// Could not read task count for recording capture `recording_index`.
    TruncatedTaskCount { recording_index: u32 },
    /// Could not read asset index for task `task_index` in recording `recording_index`.
    TruncatedTaskAssetIndex {
        recording_index: u32,
        task_index: u32,
    },
    /// Parsed `asset_index` is `>= asset_count`.
    OutOfBoundsAssetIndex {
        recording_index: u32,
        task_index: u32,
        asset_index: u32,
    },
}

/// Parsed `.capt` binary archive referencing asset byte spans in the original buffer
/// plus owned timeline task lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCaptureArchive {
    pub metadata: CaptureMetadata,
    pub asset_spans: Vec<AssetByteSpan>,
    pub recordings: Vec<Vec<u32>>,
}

struct NativeCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NativeCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u32(&mut self) -> Option<u32> {
        let end = self.pos.checked_add(4)?;
        if end > self.data.len() {
            return None;
        }
        let bytes: [u8; 4] = [
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ];
        self.pos = end;
        Some(u32::from_ne_bytes(bytes))
    }

    fn read_span(&mut self, len: usize) -> Option<AssetByteSpan> {
        let end = self.pos.checked_add(len)?;
        if end > self.data.len() {
            return None;
        }
        let span = AssetByteSpan {
            offset: self.pos,
            len,
        };
        self.pos = end;
        Some(span)
    }
}

/// Parses and validates a `.capt` binary stream, matching `SkCapture::MakeFromData`.
pub fn parse_capt(data: &[u8]) -> Result<ParsedCaptureArchive, CaptureParseError> {
    let mut cursor = NativeCursor::new(data);

    let magic1 = cursor.read_u32().ok_or(CaptureParseError::InvalidMagic)?;
    let magic2 = cursor.read_u32().ok_or(CaptureParseError::InvalidMagic)?;
    if magic1 != CAPTURE_MAGIC_1 || magic2 != CAPTURE_MAGIC_2 {
        return Err(CaptureParseError::InvalidMagic);
    }

    let version = cursor
        .read_u32()
        .ok_or(CaptureParseError::UnsupportedVersion(u32::MAX))?;
    if version != CAPTURE_VERSION {
        return Err(CaptureParseError::UnsupportedVersion(version));
    }

    let asset_count = cursor
        .read_u32()
        .ok_or(CaptureParseError::TruncatedCounts)?;
    let recording_count = cursor
        .read_u32()
        .ok_or(CaptureParseError::TruncatedCounts)?;

    // Cap preallocation against remaining bytes so corrupt headers cannot trigger OOM.
    let remaining_after_header = data.len().saturating_sub(cursor.pos);
    let max_possible_assets = remaining_after_header / 4;
    if (asset_count as usize) > max_possible_assets {
        return Err(CaptureParseError::TruncatedAssetSize {
            index: max_possible_assets as u32,
        });
    }

    let mut asset_spans = Vec::with_capacity(asset_count as usize);
    for i in 0..asset_count {
        let pic_size = cursor
            .read_u32()
            .ok_or(CaptureParseError::TruncatedAssetSize { index: i })?;
        let span = cursor
            .read_span(pic_size as usize)
            .ok_or(CaptureParseError::TruncatedAssetData { index: i })?;
        asset_spans.push(span);
    }

    let remaining_after_assets = data.len().saturating_sub(cursor.pos);
    let max_possible_recs = remaining_after_assets / 4;
    if (recording_count as usize) > max_possible_recs {
        return Err(CaptureParseError::TruncatedTaskCount {
            recording_index: max_possible_recs as u32,
        });
    }

    let mut recordings = Vec::with_capacity(recording_count as usize);
    for i in 0..recording_count {
        let task_count = cursor
            .read_u32()
            .ok_or(CaptureParseError::TruncatedTaskCount { recording_index: i })?;
        let remaining_for_tasks = data.len().saturating_sub(cursor.pos);
        if (task_count as usize) > remaining_for_tasks / 4 {
            return Err(CaptureParseError::TruncatedTaskAssetIndex {
                recording_index: i,
                task_index: (remaining_for_tasks / 4) as u32,
            });
        }
        let mut tasks = Vec::with_capacity(task_count as usize);
        for j in 0..task_count {
            let asset_idx = cursor.read_u32().ok_or(
                CaptureParseError::TruncatedTaskAssetIndex {
                    recording_index: i,
                    task_index: j,
                },
            )?;
            if asset_idx >= asset_count {
                return Err(CaptureParseError::OutOfBoundsAssetIndex {
                    recording_index: i,
                    task_index: j,
                    asset_index: asset_idx,
                });
            }
            tasks.push(asset_idx);
        }
        recordings.push(tasks);
    }

    Ok(ParsedCaptureArchive {
        metadata: CaptureMetadata {
            version,
            num_assets: asset_count,
            num_recording_captures: recording_count,
        },
        asset_spans,
        recordings,
    })
}

/// Incremental `.capt` encoder used by `SkCapture::serializeCapture`.
#[derive(Debug, Default, Clone)]
pub struct CaptureEncoder {
    assets: Vec<Vec<u8>>,
    recordings: Vec<Vec<u32>>,
}

impl CaptureEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_asset_bytes(&mut self, bytes: &[u8]) {
        self.assets.push(bytes.to_vec());
    }

    pub fn push_recording_tasks(&mut self, asset_indices: &[u32]) {
        self.recordings.push(asset_indices.to_vec());
    }

    pub fn asset_count(&self) -> u32 {
        self.assets.len() as u32
    }

    pub fn recording_count(&self) -> u32 {
        self.recordings.len() as u32
    }

    /// Serializes all added assets and recordings into `.capt` binary format,
    /// matching `SkCapture::serializeCapture` byte-for-byte.
    pub fn finish(&self) -> Vec<u8> {
        let mut total_size: usize = 5 * 4;
        for a in &self.assets {
            total_size = total_size.saturating_add(4).saturating_add(a.len());
        }
        for r in &self.recordings {
            total_size = total_size
                .saturating_add(4)
                .saturating_add(r.len().saturating_mul(4));
        }

        let mut out = Vec::with_capacity(total_size);
        out.extend_from_slice(&CAPTURE_MAGIC_1.to_ne_bytes());
        out.extend_from_slice(&CAPTURE_MAGIC_2.to_ne_bytes());
        out.extend_from_slice(&CAPTURE_VERSION.to_ne_bytes());
        out.extend_from_slice(&(self.assets.len() as u32).to_ne_bytes());
        out.extend_from_slice(&(self.recordings.len() as u32).to_ne_bytes());

        for a in &self.assets {
            out.extend_from_slice(&(a.len() as u32).to_ne_bytes());
            out.extend_from_slice(a);
        }

        for r in &self.recordings {
            out.extend_from_slice(&(r.len() as u32).to_ne_bytes());
            for &idx in r {
                out.extend_from_slice(&idx.to_ne_bytes());
            }
        }
        out
    }
}

/// Returns the 4-byte native-endian placeholder payload written by `SkCapture::serializeImageProc`.
pub fn serialize_image_placeholder() -> [u8; 4] {
    PLACEHOLDER_IMAGE_CONTENT_ID.to_ne_bytes()
}

/// Bounds check matching `SkCapture::getAsset` and `SkCapture::getRecordingCapture`.
pub fn is_valid_index(index: i32, len: usize) -> bool {
    index >= 0 && (index as usize) < len
}

/// Asset identity key `(pixel_storage_id, content_id)` for capture registries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AssetKey {
    pub pixel_storage_id: u32,
    pub content_id: u32,
}

/// Asset registry tracking flat indices and `(pixel_storage_id, content_id)` lookups.
#[derive(Debug, Default, Clone)]
pub struct CaptureAssetRegistry {
    by_key: HashMap<AssetKey, u32>,
    next_index: u32,
}

impl CaptureAssetRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an asset with optional `(storage_id, content_id)` identity and returns its flat index.
    pub fn register(&mut self, key: Option<AssetKey>) -> u32 {
        let idx = self.next_index;
        self.next_index = self.next_index.saturating_add(1);
        if let Some(k) = key {
            self.by_key.insert(k, idx);
        }
        idx
    }

    pub fn lookup(&self, key: AssetKey) -> Option<u32> {
        self.by_key.get(&key).copied()
    }

    pub fn len(&self) -> u32 {
        self.next_index
    }

    pub fn is_empty(&self) -> bool {
        self.next_index == 0
    }
}

// ============================================================================
// SkCaptureCanvas state machine
// ============================================================================

/// Action returned by `poll_capture_status` for `SkCaptureCanvas`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPollAction {
    /// Capturing state did not change; no canvas list mutation needed.
    None = 0,
    /// Transitioned `false -> true`: attach recording canvas.
    AttachRecording = 1,
    /// Transitioned `true -> false`: detach recording canvas.
    DetachRecording = 2,
}

/// Evaluates `SkCaptureCanvas::pollCapturingStatus`.
pub fn poll_capture_status(was_capturing: bool, manager_capturing: bool) -> (bool, CanvasPollAction) {
    if was_capturing == manager_capturing {
        (was_capturing, CanvasPollAction::None)
    } else if manager_capturing {
        (true, CanvasPollAction::AttachRecording)
    } else {
        (false, CanvasPollAction::DetachRecording)
    }
}

/// Evaluates `SkCaptureCanvas::snapPicture`.
///
/// Returns `(new_capturing, should_detach_and_finish)`.
pub fn snap_picture_transition(was_capturing: bool) -> (bool, bool) {
    if !was_capturing {
        (false, false)
    } else {
        (false, true)
    }
}

// ============================================================================
// SkCaptureManager orchestration
// ============================================================================

/// Action returned by `manager_toggle_action` for `SkCaptureManager::toggleCapture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagerToggleAction {
    /// `capturing == currently_capturing`: no transition.
    NoChange = 0,
    /// `false -> true`: create fresh empty active capture.
    StartCapture = 1,
    /// `true -> false`: capture uninserted draw tasks and move active capture to last capture.
    StopCapture = 2,
}

/// Evaluates `SkCaptureManager::toggleCapture(bool capturing)`.
pub fn manager_toggle_action(currently_capturing: bool, desired_capturing: bool) -> ManagerToggleAction {
    if currently_capturing == desired_capturing {
        ManagerToggleAction::NoChange
    } else if desired_capturing {
        ManagerToggleAction::StartCapture
    } else {
        ManagerToggleAction::StopCapture
    }
}

/// Evaluates `SkCaptureManager::snapDrawTasksForStorageIDs` filtering.
///
/// For each candidate canvas entry, `has_storage[i]` indicates whether the canvas has a valid
/// surface and pixel storage, and `candidate_storage_ids[i]` holds its storage ID.
/// Returns the ordered list of canvas indices whose storage ID appears in `filter_ids`.
pub fn filter_matching_storage_indices(
    is_capturing: bool,
    has_storage: &[bool],
    candidate_storage_ids: &[u32],
    filter_ids: &[u32],
) -> Vec<usize> {
    if !is_capturing || filter_ids.is_empty() {
        return Vec::new();
    }
    let n = has_storage.len().min(candidate_storage_ids.len());
    let mut out = Vec::new();
    for i in 0..n {
        if has_storage[i] && filter_ids.contains(&candidate_storage_ids[i]) {
            out.push(i);
        }
    }
    out
}

/// Evaluates `SkCaptureManager::onInsertRecording` flat asset indexing.
///
/// Given the current number of assets already in `fActiveCapture` and a boolean slice
/// indicating which incoming `capturedPictures` entries are non-null with a non-null picture,
/// returns `(new_asset_count, draw_task_asset_indices)`.
pub fn build_recording_task_indices(
    current_asset_count: u32,
    valid_asset_flags: &[bool],
) -> (u32, Vec<u32>) {
    let mut count = current_asset_count;
    let mut indices = Vec::new();
    for &valid in valid_asset_flags {
        if valid {
            let idx = count;
            count = count.saturating_add(1);
            indices.push(idx);
        }
    }
    (count, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_byte_tags_match_skia() {
        assert_eq!(CAPTURE_MAGIC_1, 0x736b_6961);
        assert_eq!(CAPTURE_MAGIC_2, 0x6361_7074);
        assert_eq!(CAPTURE_VERSION, 0);
    }

    #[test]
    fn roundtrip_empty_archive() {
        let enc = CaptureEncoder::new();
        let bytes = enc.finish();
        assert_eq!(bytes.len(), 20);
        let parsed = parse_capt(&bytes).expect("empty archive must parse");
        assert_eq!(parsed.metadata, CaptureMetadata::empty());
        assert!(parsed.asset_spans.is_empty());
        assert!(parsed.recordings.is_empty());
    }

    #[test]
    fn roundtrip_populated_archive() {
        let mut enc = CaptureEncoder::new();
        enc.push_asset_bytes(b"pic0-bytes");
        enc.push_asset_bytes(b"pic1-longer-payload");
        enc.push_recording_tasks(&[0]);
        enc.push_recording_tasks(&[]);
        enc.push_recording_tasks(&[1, 0]);
        assert_eq!(enc.asset_count(), 2);
        assert_eq!(enc.recording_count(), 3);

        let bytes = enc.finish();
        let parsed = parse_capt(&bytes).expect("populated archive must parse");
        assert_eq!(
            parsed.metadata,
            CaptureMetadata {
                version: 0,
                num_assets: 2,
                num_recording_captures: 3,
            }
        );
        assert_eq!(parsed.asset_spans.len(), 2);
        assert_eq!(
            &bytes[parsed.asset_spans[0].offset..parsed.asset_spans[0].offset + parsed.asset_spans[0].len],
            b"pic0-bytes"
        );
        assert_eq!(
            &bytes[parsed.asset_spans[1].offset..parsed.asset_spans[1].offset + parsed.asset_spans[1].len],
            b"pic1-longer-payload"
        );
        assert_eq!(parsed.recordings, vec![vec![0], vec![], vec![1, 0]]);
    }

    #[test]
    fn parse_rejects_bad_magic_version_truncation_and_oob() {
        assert_eq!(parse_capt(&[]), Err(CaptureParseError::InvalidMagic));
        assert_eq!(parse_capt(&[0; 8]), Err(CaptureParseError::InvalidMagic));

        // Bad version
        let mut bad_ver = Vec::new();
        bad_ver.extend_from_slice(&CAPTURE_MAGIC_1.to_ne_bytes());
        bad_ver.extend_from_slice(&CAPTURE_MAGIC_2.to_ne_bytes());
        bad_ver.extend_from_slice(&99u32.to_ne_bytes());
        assert_eq!(
            parse_capt(&bad_ver),
            Err(CaptureParseError::UnsupportedVersion(99))
        );

        // Truncated counts
        let mut trunc_counts = Vec::new();
        trunc_counts.extend_from_slice(&CAPTURE_MAGIC_1.to_ne_bytes());
        trunc_counts.extend_from_slice(&CAPTURE_MAGIC_2.to_ne_bytes());
        trunc_counts.extend_from_slice(&CAPTURE_VERSION.to_ne_bytes());
        trunc_counts.extend_from_slice(&1u32.to_ne_bytes());
        assert_eq!(
            parse_capt(&trunc_counts),
            Err(CaptureParseError::TruncatedCounts)
        );

        // Truncated asset data
        let mut trunc_data = Vec::new();
        trunc_data.extend_from_slice(&CAPTURE_MAGIC_1.to_ne_bytes());
        trunc_data.extend_from_slice(&CAPTURE_MAGIC_2.to_ne_bytes());
        trunc_data.extend_from_slice(&CAPTURE_VERSION.to_ne_bytes());
        trunc_data.extend_from_slice(&1u32.to_ne_bytes());
        trunc_data.extend_from_slice(&0u32.to_ne_bytes());
        trunc_data.extend_from_slice(&100u32.to_ne_bytes());
        trunc_data.extend_from_slice(&[1, 2, 3]);
        assert_eq!(
            parse_capt(&trunc_data),
            Err(CaptureParseError::TruncatedAssetData { index: 0 })
        );

        // Out-of-bounds asset index in recording task
        let mut oob = Vec::new();
        oob.extend_from_slice(&CAPTURE_MAGIC_1.to_ne_bytes());
        oob.extend_from_slice(&CAPTURE_MAGIC_2.to_ne_bytes());
        oob.extend_from_slice(&CAPTURE_VERSION.to_ne_bytes());
        oob.extend_from_slice(&1u32.to_ne_bytes()); // 1 asset
        oob.extend_from_slice(&1u32.to_ne_bytes()); // 1 recording
        oob.extend_from_slice(&2u32.to_ne_bytes()); // asset 0 size = 2
        oob.extend_from_slice(&[0xAA, 0xBB]);
        oob.extend_from_slice(&1u32.to_ne_bytes()); // 1 task
        oob.extend_from_slice(&1u32.to_ne_bytes()); // asset_idx = 1 (OOB!)
        assert_eq!(
            parse_capt(&oob),
            Err(CaptureParseError::OutOfBoundsAssetIndex {
                recording_index: 0,
                task_index: 0,
                asset_index: 1,
            })
        );
    }

    #[test]
    fn placeholder_and_index_checks() {
        assert_eq!(serialize_image_placeholder(), (-1i32).to_ne_bytes());
        assert!(!is_valid_index(-1, 3));
        assert!(is_valid_index(0, 3));
        assert!(is_valid_index(2, 3));
        assert!(!is_valid_index(3, 3));
        assert!(!is_valid_index(0, 0));
    }

    #[test]
    fn asset_registry_tracks_keys() {
        let mut reg = CaptureAssetRegistry::new();
        assert!(reg.is_empty());
        let k0 = AssetKey {
            pixel_storage_id: 7,
            content_id: 1,
        };
        assert_eq!(reg.register(Some(k0)), 0);
        assert_eq!(reg.register(None), 1);
        assert_eq!(reg.len(), 2);
        assert_eq!(reg.lookup(k0), Some(0));
        assert_eq!(
            reg.lookup(AssetKey {
                pixel_storage_id: 7,
                content_id: 2
            }),
            None
        );
    }

    #[test]
    fn canvas_and_manager_state_machines() {
        assert_eq!(poll_capture_status(false, false), (false, CanvasPollAction::None));
        assert_eq!(
            poll_capture_status(false, true),
            (true, CanvasPollAction::AttachRecording)
        );
        assert_eq!(poll_capture_status(true, true), (true, CanvasPollAction::None));
        assert_eq!(
            poll_capture_status(true, false),
            (false, CanvasPollAction::DetachRecording)
        );

        assert_eq!(snap_picture_transition(false), (false, false));
        assert_eq!(snap_picture_transition(true), (false, true));

        assert_eq!(manager_toggle_action(false, false), ManagerToggleAction::NoChange);
        assert_eq!(manager_toggle_action(false, true), ManagerToggleAction::StartCapture);
        assert_eq!(manager_toggle_action(true, true), ManagerToggleAction::NoChange);
        assert_eq!(manager_toggle_action(true, false), ManagerToggleAction::StopCapture);

        assert_eq!(
            filter_matching_storage_indices(
                true,
                &[true, false, true, true],
                &[10, 20, 30, 10],
                &[30, 10],
            ),
            vec![0, 2, 3]
        );
        assert!(filter_matching_storage_indices(false, &[true], &[10], &[10]).is_empty());
        assert!(filter_matching_storage_indices(true, &[true], &[10], &[]).is_empty());

        let (new_count, tasks) = build_recording_task_indices(2, &[true, false, true, true]);
        assert_eq!(new_count, 5);
        assert_eq!(tasks, vec![2, 3, 4]);
    }
}
