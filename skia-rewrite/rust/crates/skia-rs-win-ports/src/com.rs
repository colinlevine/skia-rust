//! COM lifecycle, HRESULT helpers, IStream/DWriteFontFileStream state machines,
//! and DirectWrite geometry sink cubic→quadratic curve simplification.
//!
//! Ports logic from:
//! - `src/utils/win/SkAutoCoInitialize.cpp`
//! - `src/utils/win/SkHRESULT.cpp`
//! - `src/utils/win/SkIStream.cpp`
//! - `src/utils/win/SkDWrite.cpp`
//! - `src/utils/win/SkDWriteFontFileStream.cpp`
//! - `src/utils/win/SkDWriteGeometrySink.cpp`

// Standard Win32 HRESULT constants.
pub const HR_S_OK: i32 = 0;
pub const HR_S_FALSE: i32 = 1;
pub const HR_E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
pub const HR_E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
pub const HR_E_FAIL: i32 = 0x8000_4005u32 as i32;
pub const HR_E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
pub const HR_E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
pub const HR_E_UNEXPECTED: i32 = 0x8000_FFFFu32 as i32;
pub const HR_RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;
pub const HR_STG_E_INVALIDFUNCTION: i32 = 0x8003_0001u32 as i32;
pub const HR_STG_E_CANTSAVE: i32 = 0x8003_0103u32 as i32;
pub const HR_STG_E_INVALIDFLAG: i32 = 0x8003_00FFu32 as i32;
pub const WIN32_ERROR_PROC_NOT_FOUND: i32 = 127;

/// Win32 `STATFLAG_NONAME`.
pub const STATFLAG_NONAME: u32 = 1;

/// Win32 `STREAM_SEEK_*` origins.
pub const STREAM_SEEK_SET: u32 = 0;
pub const STREAM_SEEK_CUR: u32 = 1;
pub const STREAM_SEEK_END: u32 = 2;

/// `D2D1_FILL_MODE` constants.
pub const D2D1_FILL_MODE_ALTERNATE: u32 = 0;
pub const D2D1_FILL_MODE_WINDING: u32 = 1;

/// `SkPathFillType` values (`kWinding = 0`, `kEvenOdd = 1`).
pub const SK_PATH_FILL_TYPE_WINDING: u32 = 0;
pub const SK_PATH_FILL_TYPE_EVEN_ODD: u32 = 1;

// ============================================================================
// SkAutoCoInitialize & SkHRESULT
// ============================================================================

/// Returns `true` if `CoInitializeEx` succeeded or COM was already initialized in another mode.
pub fn co_init_succeeded(hr: i32) -> bool {
    hr >= 0 || hr == HR_RPC_E_CHANGED_MODE
}

/// Returns `true` if `~SkAutoCoInitialize` should call `CoUninitialize`.
pub fn co_init_should_uninit(hr: i32) -> bool {
    hr >= 0
}

/// Mirrors Win32 `HRESULT_FROM_WIN32(x)`.
pub fn hresult_from_win32(win32_err: u32) -> i32 {
    let signed = win32_err as i32;
    if signed <= 0 {
        signed
    } else {
        ((win32_err & 0x0000_FFFF) | (7 << 16) | 0x8000_0000) as i32
    }
}

/// Mirrors `SkDWrite.cpp` fallback when `GetProcAddress` fails.
pub fn proc_not_found_hr(last_error: u32) -> i32 {
    let hr = hresult_from_win32(last_error);
    // Win32 IS_ERROR(hr) is ((unsigned long)(hr) >> 31 == SEVERITY_ERROR) i.e. hr < 0.
    if hr < 0 {
        hr
    } else {
        WIN32_ERROR_PROC_NOT_FOUND
    }
}

/// Formats the diagnostic string produced by `SkTraceHR`.
pub fn format_trace_hr(
    file: &str,
    line: u32,
    hr: i32,
    msg: Option<&str>,
    sys_error_text: Option<&str>,
) -> String {
    let mut out = String::new();
    if let Some(m) = msg {
        out.push_str(m);
        out.push('\n');
    }
    out.push_str(&format!("{}({}) : error 0x{:x}: ", file, line, hr as u32));
    match sys_error_text {
        Some(text) => out.push_str(text),
        None => out.push_str("<unknown>\n"),
    }
    out
}

// ============================================================================
// COM Reference Counter State Machine
// ============================================================================

/// Safe state machine for COM `AddRef`/`Release` semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComRefCount {
    count: u32,
}

impl ComRefCount {
    pub fn new() -> Self {
        Self { count: 1 }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn add_ref(&mut self) -> u32 {
        self.count = self.count.saturating_add(1);
        self.count
    }

    /// Decrements the refcount and returns `(new_count, should_delete)`.
    pub fn release(&mut self) -> (u32, bool) {
        self.count = self.count.saturating_sub(1);
        (self.count, self.count == 0)
    }
}

impl Default for ComRefCount {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// SkIStream / SkWIStream Seek & Read/Stat State Machine
// ============================================================================

/// Planned seek action for `SkIStream::Seek`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IStreamSeekAction {
    /// Rewind underlying `SkStream` and skip `skip_bytes`.
    RewindAndSkip { skip_bytes: usize },
    /// Skip `skip_bytes` relative to current position.
    SkipRelative { skip_bytes: usize },
    /// Unsupported `dwOrigin` (`STG_E_INVALIDFUNCTION`).
    InvalidOrigin,
}

/// Safe state machine backing `SkIStream`.
#[derive(Debug, Clone, Copy, Default)]
pub struct IStreamState {
    location: u64,
}

impl IStreamState {
    pub fn new() -> Self {
        Self { location: 0 }
    }

    pub fn from_location(location: u64) -> Self {
        Self { location }
    }

    pub fn location(&self) -> u64 {
        self.location
    }

    /// Updates state after a `Read` call and returns `S_OK` or `S_FALSE`.
    pub fn record_read(&mut self, requested: u32, actual: u32) -> i32 {
        self.location = self.location.wrapping_add(actual as u64);
        if actual == requested {
            HR_S_OK
        } else {
            HR_S_FALSE
        }
    }

    /// Plans a `Seek` call given `distance`, `origin`, and stream `length`.
    pub fn plan_seek(&self, distance: i64, origin: u32, stream_length: usize) -> IStreamSeekAction {
        match origin {
            STREAM_SEEK_SET => IStreamSeekAction::RewindAndSkip {
                skip_bytes: distance as usize,
            },
            STREAM_SEEK_CUR => IStreamSeekAction::SkipRelative {
                skip_bytes: distance as usize,
            },
            STREAM_SEEK_END => {
                let target = (stream_length as i64).wrapping_add(distance) as usize;
                IStreamSeekAction::RewindAndSkip { skip_bytes: target }
            }
            _ => IStreamSeekAction::InvalidOrigin,
        }
    }

    /// Finalizes a `Seek` call after the C++ bridge performs rewind/skip.
    ///
    /// Returns `(hresult, new_location)`.
    pub fn finish_seek(
        &mut self,
        origin: u32,
        rewind_ok: bool,
        requested_skip: usize,
        actual_skipped: usize,
    ) -> (i32, u64) {
        let hr = match origin {
            STREAM_SEEK_SET | STREAM_SEEK_END => {
                if !rewind_ok {
                    HR_E_FAIL
                } else {
                    self.location = actual_skipped as u64;
                    if actual_skipped != requested_skip {
                        HR_E_FAIL
                    } else {
                        HR_S_OK
                    }
                }
            }
            STREAM_SEEK_CUR => {
                self.location = self.location.wrapping_add(actual_skipped as u64);
                if actual_skipped != requested_skip {
                    HR_E_FAIL
                } else {
                    HR_S_OK
                }
            }
            _ => HR_STG_E_INVALIDFUNCTION,
        };
        (hr, self.location)
    }

    /// Validates `Stat` flags (`STATFLAG_NONAME` must be set).
    pub fn validate_stat_flags(grf_stat_flag: u32) -> i32 {
        if (grf_stat_flag & STATFLAG_NONAME) == 0 {
            HR_STG_E_INVALIDFLAG
        } else {
            HR_S_OK
        }
    }
}

// ============================================================================
// SkDWriteFontFileStream & Wrapper State Machine
// ============================================================================

/// Safe position & bounds state machine backing `SkDWriteFontFileStream`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DWriteStreamState {
    pos: usize,
}

impl DWriteStreamState {
    pub fn new() -> Self {
        Self { pos: 0 }
    }

    pub fn from_pos(pos: usize) -> Self {
        Self { pos }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn rewind(&mut self) {
        self.pos = 0;
    }

    pub fn is_at_end(&self, file_size: usize) -> bool {
        self.pos == file_size
    }

    /// Implements `read(nullptr, size)` skip semantics.
    pub fn skip(&mut self, file_size: usize, size: usize) -> usize {
        if self.pos.saturating_add(size) > file_size {
            let skipped = file_size.saturating_sub(self.pos);
            self.pos = file_size;
            skipped
        } else {
            self.pos += size;
            size
        }
    }

    /// Advances position after a successful fragment read of `bytes_read`.
    pub fn record_read(&mut self, bytes_read: usize) {
        self.pos = self.pos.saturating_add(bytes_read);
    }

    /// Computes fallback clamped read length when `ReadFileFragment` fails.
    ///
    /// Returns `Some(clamped_len)` only when `pos + size > file_size` (matching upstream).
    pub fn fallback_clamped_read_len(&self, file_size: usize, requested: usize) -> Option<usize> {
        if self.pos.saturating_add(requested) <= file_size {
            None
        } else {
            Some(file_size.saturating_sub(self.pos))
        }
    }

    /// Seeks to `position`, clamped to `file_size`.
    pub fn seek(&mut self, file_size: usize, position: usize) -> usize {
        self.pos = position.min(file_size);
        self.pos
    }

    /// Moves by signed `offset`, matching `seek(fPos + offset)`.
    pub fn move_offset(&mut self, file_size: usize, offset: i64) -> usize {
        let target = if offset < 0 {
            self.pos.wrapping_sub(offset.unsigned_abs() as usize)
        } else {
            self.pos.wrapping_add(offset as usize)
        };
        self.seek(file_size, target)
    }

    /// Validates fragment bounds for `SkDWriteFontFileStreamWrapper::ReadFileFragment`.
    pub fn validate_fragment_bounds(
        file_size: u64,
        file_offset: u64,
        fragment_size: u64,
        max_usize: u64,
    ) -> bool {
        if file_offset > file_size || fragment_size > file_size - file_offset {
            return false;
        }
        match file_offset.checked_add(fragment_size) {
            Some(end) => end <= max_usize,
            None => false,
        }
    }
}

// ============================================================================
// SkDWriteGeometrySink (10-ULP quadratic detection & path emission)
// ============================================================================

/// Converts IEEE-754 sign-and-magnitude float bits to a lexicographically ordered biased integer.
///
/// Matches `SkFloatingPoint<float, 10>::SignAndMagnitudeToBiased`.
fn sign_and_magnitude_to_biased(bits: u32) -> u32 {
    const SIGN_BIT_MASK: u32 = 1u32 << 31;
    if (bits & SIGN_BIT_MASK) != 0 {
        !bits + 1
    } else {
        bits | SIGN_BIT_MASK
    }
}

/// Returns `true` iff `a` and `b` are within 10 ULPs (`SkFloatingPoint<float, 10>::AlmostEquals`).
pub fn almost_equals_ulps_10(a: f32, b: f32) -> bool {
    if a.is_nan() || b.is_nan() {
        return false;
    }
    let ba = sign_and_magnitude_to_biased(a.to_bits());
    let bb = sign_and_magnitude_to_biased(b.to_bits());
    ba.abs_diff(bb) <= 10
}

/// Checks if a cubic Bezier segment `p0..p3` is an elevated quadratic Bezier and returns `Q1`.
///
/// Exact port of `check_quadratic` in `src/utils/win/SkDWriteGeometrySink.cpp`.
pub fn check_quadratic(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) -> Option<[f32; 2]> {
    let dx10 = p1[0] - p0[0];
    let dx23 = p2[0] - p3[0];
    let mid_x = p0[0] + dx10 * 3.0 / 2.0;
    if !almost_equals_ulps_10(mid_x, (dx23 * 3.0 / 2.0) + p3[0]) {
        return None;
    }
    let dy10 = p1[1] - p0[1];
    let dy23 = p2[1] - p3[1];
    let mid_y = p0[1] + dy10 * 3.0 / 2.0;
    if !almost_equals_ulps_10(mid_y, (dy23 * 3.0 / 2.0) + p3[1]) {
        return None;
    }
    Some([mid_x, mid_y])
}

/// Path command emitted by geometry sinks (shared by DirectWrite & GDI outline decoders).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Maps `D2D1_FILL_MODE` to `SkPathFillType` integer (`0 = kWinding`, `1 = kEvenOdd`).
pub fn d2d1_fill_mode_to_sk(fill_mode: u32) -> Option<u32> {
    match fill_mode {
        D2D1_FILL_MODE_ALTERNATE => Some(SK_PATH_FILL_TYPE_EVEN_ODD),
        D2D1_FILL_MODE_WINDING => Some(SK_PATH_FILL_TYPE_WINDING),
        _ => None,
    }
}

/// Stateful converter backing `SkDWriteGeometrySink`.
#[derive(Debug, Clone, Default)]
pub struct DWriteGeometrySinkState {
    started: bool,
    current: [f32; 2],
}

impl DWriteGeometrySinkState {
    pub fn new() -> Self {
        Self {
            started: false,
            current: [0.0, 0.0],
        }
    }

    pub fn from_parts(started: bool, x: f32, y: f32) -> Self {
        Self {
            started,
            current: [x, y],
        }
    }

    pub fn started(&self) -> bool {
        self.started
    }

    pub fn current(&self) -> [f32; 2] {
        self.current
    }

    pub fn begin_figure(&mut self, start_x: f32, start_y: f32) {
        self.started = false;
        self.current = [start_x, start_y];
    }

    #[inline]
    fn current_is_not(&self, pt: [f32; 2]) -> bool {
        self.current[0] != pt[0] || self.current[1] != pt[1]
    }

    #[inline]
    fn going_to(&mut self, pt: [f32; 2], out: &mut Vec<PathCmd>) {
        if !self.started {
            self.started = true;
            out.push(PathCmd::MoveTo(self.current[0], self.current[1]));
        }
        self.current = pt;
    }

    pub fn add_lines(&mut self, points: &[[f32; 2]], out: &mut Vec<PathCmd>) {
        for &pt in points {
            if self.current_is_not(pt) {
                self.going_to(pt, out);
                out.push(PathCmd::LineTo(pt[0], pt[1]));
            }
        }
    }

    pub fn add_beziers(&mut self, beziers: &[([f32; 2], [f32; 2], [f32; 2])], out: &mut Vec<PathCmd>) {
        for &(p1, p2, p3) in beziers {
            if self.current_is_not(p1) || self.current_is_not(p2) || self.current_is_not(p3) {
                let p0 = self.current;
                self.going_to(p3, out);
                if let Some(qp1) = check_quadratic(p0, p1, p2, p3) {
                    out.push(PathCmd::QuadTo(qp1[0], qp1[1], p3[0], p3[1]));
                } else {
                    out.push(PathCmd::CubicTo(p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]));
                }
            }
        }
    }

    pub fn end_figure(&mut self, out: &mut Vec<PathCmd>) {
        if self.started {
            out.push(PathCmd::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn com_init_and_hresult_rules() {
        assert!(co_init_succeeded(HR_S_OK));
        assert!(co_init_succeeded(HR_S_FALSE));
        assert!(co_init_succeeded(HR_RPC_E_CHANGED_MODE));
        assert!(!co_init_succeeded(HR_E_FAIL));

        assert!(co_init_should_uninit(HR_S_OK));
        assert!(!co_init_should_uninit(HR_RPC_E_CHANGED_MODE));

        assert_eq!(hresult_from_win32(0), 0);
        assert_eq!(hresult_from_win32(2), 0x8007_0002u32 as i32);
        assert_eq!(proc_not_found_hr(0), WIN32_ERROR_PROC_NOT_FOUND);
        assert_eq!(proc_not_found_hr(127), 0x8007_007Fu32 as i32);
    }

    #[test]
    fn istream_seek_state_machine() {
        let mut st = IStreamState::new();
        assert_eq!(st.record_read(10, 10), HR_S_OK);
        assert_eq!(st.location(), 10);
        assert_eq!(st.record_read(10, 4), HR_S_FALSE);
        assert_eq!(st.location(), 14);

        assert_eq!(
            st.plan_seek(5, STREAM_SEEK_SET, 100),
            IStreamSeekAction::RewindAndSkip { skip_bytes: 5 }
        );
        let (hr, pos) = st.finish_seek(STREAM_SEEK_SET, true, 5, 5);
        assert_eq!(hr, HR_S_OK);
        assert_eq!(pos, 5);

        assert_eq!(
            st.plan_seek(-10, STREAM_SEEK_END, 100),
            IStreamSeekAction::RewindAndSkip { skip_bytes: 90 }
        );
        let (hr, pos) = st.finish_seek(STREAM_SEEK_END, true, 90, 90);
        assert_eq!(hr, HR_S_OK);
        assert_eq!(pos, 90);

        assert_eq!(
            st.plan_seek(0, 99, 100),
            IStreamSeekAction::InvalidOrigin
        );
        assert_eq!(IStreamState::validate_stat_flags(STATFLAG_NONAME), HR_S_OK);
        assert_eq!(IStreamState::validate_stat_flags(0), HR_STG_E_INVALIDFLAG);
    }

    #[test]
    fn dwrite_stream_bounds_and_seek() {
        let mut st = DWriteStreamState::new();
        assert_eq!(st.skip(100, 30), 30);
        assert_eq!(st.pos(), 30);
        assert_eq!(st.skip(100, 90), 70);
        assert!(st.is_at_end(100));
        st.rewind();
        assert_eq!(st.pos(), 0);
        assert_eq!(st.seek(100, 50), 50);
        assert_eq!(st.fallback_clamped_read_len(100, 40), None);
        assert_eq!(st.fallback_clamped_read_len(100, 80), Some(50));

        assert!(DWriteStreamState::validate_fragment_bounds(100, 20, 80, usize::MAX as u64));
        assert!(!DWriteStreamState::validate_fragment_bounds(100, 21, 80, usize::MAX as u64));
        assert!(!DWriteStreamState::validate_fragment_bounds(100, 101, 0, usize::MAX as u64));
    }

    #[test]
    fn geometry_sink_quadratic_detection_and_cubic_fallback() {
        // Exact degree-elevated quadratic from Q0=(0,0), Q1=(6,12), Q2=(12,0):
        // C1 = Q0 + 2/3*(Q1 - Q0) = (4, 8), C2 = Q2 + 2/3*(Q1 - Q2) = (8, 8)
        let mut sink = DWriteGeometrySinkState::new();
        let mut cmds = Vec::new();
        sink.begin_figure(0.0, 0.0);
        sink.add_beziers(&[([4.0, 8.0], [8.0, 8.0], [12.0, 0.0])], &mut cmds);
        sink.end_figure(&mut cmds);

        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[0], PathCmd::MoveTo(0.0, 0.0));
        assert_eq!(cmds[1], PathCmd::QuadTo(6.0, 12.0, 12.0, 0.0));
        assert_eq!(cmds[2], PathCmd::Close);

        // Non-quadratic cubic stays cubic
        let mut cmds2 = Vec::new();
        sink.begin_figure(0.0, 0.0);
        sink.add_beziers(&[([1.0, 10.0], [9.0, 2.0], [10.0, 0.0])], &mut cmds2);
        sink.end_figure(&mut cmds2);
        assert_eq!(
            cmds2[1],
            PathCmd::CubicTo(1.0, 10.0, 9.0, 2.0, 10.0, 0.0)
        );
    }

    #[test]
    fn ulp_10_comparison() {
        assert!(almost_equals_ulps_10(0.0, -0.0));
        assert!(!almost_equals_ulps_10(f32::NAN, 0.0));
        assert!(almost_equals_ulps_10(1.0, f32::from_bits(1.0f32.to_bits() + 10)));
        assert!(!almost_equals_ulps_10(1.0, f32::from_bits(1.0f32.to_bits() + 11)));
    }

    #[test]
    fn com_refcount_and_trace_hr() {
        let mut rc = ComRefCount::new();
        assert_eq!(rc.count(), 1);
        assert_eq!(rc.add_ref(), 2);
        assert_eq!(rc.release(), (1, false));
        assert_eq!(rc.release(), (0, true));

        let msg = format_trace_hr("test.cpp", 42, HR_E_FAIL, Some("oops"), None);
        assert!(msg.contains("oops\n"));
        assert!(msg.contains("test.cpp(42) : error 0x80004005: <unknown>\n"));
    }
}
