//! Debugger player state & command inspection (`debugger_bindings.cpp`),
//! GM / test runner digest/resource/context logic (`gm_bindings.cpp`),
//! Viewer slide routing (`viewer_bindings.cpp`), and WASM SIMD float/int
//! capability matrix & reference 4-lane evaluator
//! (`simd_float_capabilities.cpp`, `simd_int_capabilities.cpp`).

use std::collections::{BTreeMap, BTreeSet};

use crate::color_matrix::IRect;

// ============================================================================
// 1. SkpDebugPlayer state & helpers (`debugger_bindings.cpp`)
// ============================================================================

/// Magic header for `SkMultiPictureDocument` files (`"Skia Multi-Picture Doc\n\n"`).
pub const MULTI_PICTURE_MAGIC: &[u8] = b"Skia Multi-Picture Doc\n\n";

/// Returns true iff `data` begins with `MULTI_PICTURE_MAGIC`.
pub fn is_multi_frame_skp(data: &[u8]) -> bool {
    data.len() >= MULTI_PICTURE_MAGIC.len() && &data[..MULTI_PICTURE_MAGIC.len()] == MULTI_PICTURE_MAGIC
}

/// Pure-Rust state machine tracking frame index, inspected layer, and per-frame
/// bounds & command counts for `SkpDebugPlayer`.
#[derive(Debug, Default)]
pub struct DebuggerPlayerState {
    frame_pointer: i32,
    inspected_layer: i32,
    frame_bounds: Vec<IRect>,
    frame_command_counts: Vec<i32>,
}

impl DebuggerPlayerState {
    pub fn new() -> Self {
        Self {
            frame_pointer: 0,
            inspected_layer: -1,
            frame_bounds: Vec::new(),
            frame_command_counts: Vec::new(),
        }
    }

    pub fn push_frame(&mut self, bounds: IRect, command_count: i32) {
        self.frame_bounds.push(bounds);
        self.frame_command_counts.push(command_count);
    }

    pub fn update_frame_command_count(&mut self, frame: usize, command_count: i32) {
        if let Some(slot) = self.frame_command_counts.get_mut(frame) {
            *slot = command_count;
        }
    }

    pub fn change_frame(&mut self, index: i32) {
        self.frame_pointer = index;
    }

    pub fn current_frame(&self) -> i32 {
        self.frame_pointer
    }

    pub fn set_inspected_layer(&mut self, node_id: i32) {
        self.inspected_layer = node_id;
    }

    pub fn inspected_layer(&self) -> i32 {
        self.inspected_layer
    }

    pub fn frame_count(&self) -> usize {
        self.frame_bounds.len()
    }

    pub fn bounds_for_frame(&self, frame: i32) -> Option<IRect> {
        if frame < 0 {
            return None;
        }
        self.frame_bounds.get(frame as usize).copied()
    }

    /// Constrains a draw command index to the current frame's command list length
    /// (`index >= cmdlen ? cmdlen - 1 : index`), matching `constrainFrameCommand`.
    pub fn constrain_frame_command(&self, index: i32, cmdlen: i32) -> i32 {
        if index >= cmdlen {
            cmdlen - 1
        } else {
            index
        }
    }
}

/// Binary-search state machine for `SkpDebugPlayer::findCommandByPixel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelSearchState {
    pub lower_bound: i32,
    pub upper_bound: i32,
    pub target_color: u32,
}

impl PixelSearchState {
    pub const fn new(command_index: i32, final_color: u32) -> Self {
        Self {
            lower_bound: 0,
            upper_bound: command_index,
            target_color: final_color,
        }
    }

    /// Returns `Some(mid)` for the next command to probe, or `None` when converged.
    pub const fn next_probe(&self) -> Option<i32> {
        if self.upper_bound - self.lower_bound > 1 {
            Some((self.upper_bound - self.lower_bound) / 2 + self.lower_bound)
        } else {
            None
        }
    }

    /// Advances the binary search after observing `observed_color` at `probed_command`.
    pub fn step(&mut self, probed_command: i32, observed_color: u32) {
        if observed_color == self.target_color {
            self.upper_bound = probed_command;
        } else {
            self.lower_bound = probed_command;
        }
    }

    pub const fn result(&self) -> i32 {
        self.upper_bound
    }
}

const BASE64_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Pure safe Rust Base64 encoder matching `SkBase64::Encode`.
pub fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0usize;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[(n & 0x3F) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

/// Encodes PNG bytes as a `data:image/png;base64,...` URI (`getImageResource`).
pub fn encode_png_data_uri(png_bytes: &[u8]) -> String {
    let mut uri = String::with_capacity(22 + png_bytes.len().div_ceil(3) * 4);
    uri.push_str("data:image/png;base64,");
    uri.push_str(&encode_base64(png_bytes));
    uri
}

// ============================================================================
// 2. GM / Test Runner helpers (`gm_bindings.cpp`)
// ============================================================================

/// Formats a 16-byte MD5 digest as a 32-character lowercase hex string.
pub fn format_md5_hex(digest: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for &b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Registry of known Gold MD5 digests and preloaded WASM test resources (`gm_bindings.cpp`).
#[derive(Debug, Default)]
pub struct GmRunnerState {
    known_digests: BTreeSet<String>,
    resources: BTreeMap<String, Vec<u8>>,
}

impl GmRunnerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_known_digest(&mut self, md5: String) {
        self.known_digests.insert(md5);
    }

    /// Returns `true` if `md5` was not previously known (and inserts it), indicating
    /// the caller should encode and return the PNG payload.
    pub fn record_digest_is_novel(&mut self, md5: &str) -> bool {
        if self.known_digests.contains(md5) {
            false
        } else {
            self.known_digests.insert(md5.to_string());
            true
        }
    }

    pub fn load_resource(&mut self, name: String, data: Vec<u8>) {
        self.resources.insert(name, data);
    }

    pub fn get_resource(&self, name: &str) -> Option<&[u8]> {
        self.resources.get(name).map(|v| v.as_slice())
    }

    pub fn digest_count(&self) -> usize {
        self.known_digests.len()
    }

    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }
}

/// Backend API classification for `gm_bindings.cpp` `ContextTypeFilterFn`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WasmTestBackend {
    OpenGl = 0,
    Mock = 1,
    Vulkan = 2,
    Metal = 3,
    Direct3D = 4,
    Dawn = 5,
    Other = 6,
}

pub const fn wasm_context_is_supported_gl(backend: WasmTestBackend) -> bool {
    matches!(backend, WasmTestBackend::OpenGl)
}

pub const fn wasm_context_is_supported_mock(backend: WasmTestBackend) -> bool {
    matches!(backend, WasmTestBackend::Mock)
}

// ============================================================================
// 3. Viewer slide resolver (`viewer_bindings.cpp`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum BuiltinViewerSlide {
    Unknown = 0,
    PathText = 1,
    TessellatedWedge = 2,
}

/// Resolves a built-in WASM Viewer slide name (`viewer_bindings.cpp`).
pub fn resolve_viewer_slide(name: &str) -> BuiltinViewerSlide {
    match name {
        "PathText" => BuiltinViewerSlide::PathText,
        "TessellatedWedge" => BuiltinViewerSlide::TessellatedWedge,
        _ => BuiltinViewerSlide::Unknown,
    }
}

// ============================================================================
// 4. WASM SIMD Float & Int Capabilities (`simd_float_capabilities.cpp`,
//    `simd_int_capabilities.cpp`)
// ============================================================================

/// WASM SIMD compilation support status documented in `wasm_tools/SIMD/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SimdCapabilityStatus {
    /// Automatically compiled into WASM SIMD operations by Emscripten (`//GOOD`).
    Good = 0,
    /// Uses explicit WASM SIMD intrinsics in `SkVx.h` (`//GOOD (FIXED)`).
    GoodFixed = 1,
    /// No compatible WASM SIMD instruction; lowered to scalar (`//not available in wasm`).
    NotAvailableInWasm = 2,
    /// Operation not applicable to this lane type (`//N/A`).
    NotApplicable = 3,
    /// Requires investigation (`//???`).
    NeedsInvestigation = 4,
}

/// Element type for WASM SIMD capability queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SimdLaneType {
    Float32x4 = 0,
    Int32x4 = 1,
}

/// Operation catalog covering every operation listed in `simd_float_capabilities.cpp`
/// and `simd_int_capabilities.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SimdOp {
    Join = 0,
    Add = 1,
    Sub = 2,
    Mul = 3,
    Div = 4,
    BitXor = 5,
    BitAnd = 6,
    BitOr = 7,
    LogicalNot = 8,
    Neg = 9,
    BitNot = 10,
    Shl = 11,
    Shr = 12,
    Eq = 13,
    Ne = 14,
    Le = 15,
    Ge = 16,
    Lt = 17,
    Gt = 18,
    Any = 19,
    All = 20,
    Max = 21,
    Min = 22,
    Pow = 23,
    Atan = 24,
    Ceil = 25,
    Floor = 26,
    Trunc = 27,
    Round = 28,
    Sqrt = 29,
    Abs = 30,
    Sin = 31,
    Cos = 32,
    Tan = 33,
    Lrint = 34,
    Rcp = 35,
    Rsqrt = 36,
    IfThenElse = 37,
    Shuffle = 38,
    Fma = 39,
    Fract = 40,
}

/// Queries the documented WASM SIMD capability for `(lane_type, op)`.
pub const fn query_simd_capability(lane: SimdLaneType, op: SimdOp) -> SimdCapabilityStatus {
    use SimdCapabilityStatus::*;
    use SimdOp::*;
    match lane {
        SimdLaneType::Float32x4 => match op {
            Add | Sub | Mul | Div | Neg | Eq | Ne | Le | Ge | Lt | Gt | Shuffle => Good,
            Max | Min | Sqrt | Abs | Rcp | Rsqrt => GoodFixed,
            Join | Pow | Atan | Ceil | Floor | Trunc | Round | Sin | Cos | Tan | Fma => {
                NotAvailableInWasm
            }
            BitXor | BitAnd | BitOr | LogicalNot | BitNot | Shl | Shr | Any | All | IfThenElse => {
                NotApplicable
            }
            Lrint | Fract => NeedsInvestigation,
        },
        SimdLaneType::Int32x4 => match op {
            Add | Sub | Mul | BitXor | BitAnd | BitOr | LogicalNot | Neg | BitNot | Shl | Shr
            | Eq | Ne | Le | Ge | Lt | Gt | Shuffle => Good,
            Any | All | Max | Min | Abs => GoodFixed,
            Join | Pow | Atan | Ceil | Floor | Sqrt | Sin | Cos | Tan | Fma => NotAvailableInWasm,
            Div | Trunc | Round | Rcp | Rsqrt | Fract => NotApplicable,
            Lrint | IfThenElse => NeedsInvestigation,
        },
    }
}

/// Default test vectors from `simd_float_capabilities.cpp`.
pub const SIMD_FLOAT_TEST_VEC1: [f32; 4] = [11.0, -22.0, 33.0, -44.0];
pub const SIMD_FLOAT_TEST_VEC2: [f32; 4] = [-0.5, 100.5, 100.5, -0.5];

/// Default test vectors from `simd_int_capabilities.cpp`.
pub const SIMD_INT_TEST_VEC1: [i32; 4] = [3, 7, 11, 23];
pub const SIMD_INT_TEST_VEC2: [i32; 4] = [1, 9, 27, 41];

/// Evaluates a 4-lane `f32x4` SIMD operation on `(a, b)` for verification/testing.
pub fn eval_f32x4_op(op: SimdOp, a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let mut out = [0.0f32; 4];
    match op {
        SimdOp::Add => {
            for i in 0..4 {
                out[i] = a[i] + b[i];
            }
        }
        SimdOp::Sub => {
            for i in 0..4 {
                out[i] = a[i] - b[i];
            }
        }
        SimdOp::Mul => {
            for i in 0..4 {
                out[i] = a[i] * b[i];
            }
        }
        SimdOp::Div => {
            for i in 0..4 {
                out[i] = a[i] / b[i];
            }
        }
        SimdOp::Neg => {
            for i in 0..4 {
                out[i] = -a[i];
            }
        }
        SimdOp::Max => {
            for i in 0..4 {
                out[i] = a[i].max(b[i]);
            }
        }
        SimdOp::Min => {
            for i in 0..4 {
                out[i] = a[i].min(b[i]);
            }
        }
        SimdOp::Sqrt => {
            for i in 0..4 {
                out[i] = a[i].sqrt();
            }
        }
        SimdOp::Abs => {
            for i in 0..4 {
                out[i] = a[i].abs();
            }
        }
        SimdOp::Rcp => {
            for i in 0..4 {
                out[i] = 1.0 / a[i];
            }
        }
        SimdOp::Rsqrt => {
            for i in 0..4 {
                out[i] = 1.0 / a[i].sqrt();
            }
        }
        SimdOp::Shuffle => {
            // <2, 1, 0, 3> shuffle from simd_float_capabilities.cpp
            out = [a[2], a[1], a[0], a[3]];
        }
        SimdOp::Fma => {
            for i in 0..4 {
                out[i] = a[i] * b[i] + a[i];
            }
        }
        SimdOp::Ceil => {
            for i in 0..4 {
                out[i] = a[i].ceil();
            }
        }
        SimdOp::Floor => {
            for i in 0..4 {
                out[i] = a[i].floor();
            }
        }
        SimdOp::Trunc => {
            for i in 0..4 {
                out[i] = a[i].trunc();
            }
        }
        SimdOp::Round => {
            for i in 0..4 {
                out[i] = a[i].round();
            }
        }
        _ => return None,
    }
    Some(out)
}

/// Evaluates a 4-lane `i32x4` SIMD operation on `(a, b)` for verification/testing.
pub fn eval_i32x4_op(op: SimdOp, a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let mut out = [0i32; 4];
    match op {
        SimdOp::Add => {
            for i in 0..4 {
                out[i] = a[i].wrapping_add(b[i]);
            }
        }
        SimdOp::Sub => {
            for i in 0..4 {
                out[i] = a[i].wrapping_sub(b[i]);
            }
        }
        SimdOp::Mul => {
            for i in 0..4 {
                out[i] = a[i].wrapping_mul(b[i]);
            }
        }
        SimdOp::BitXor => {
            for i in 0..4 {
                out[i] = a[i] ^ b[i];
            }
        }
        SimdOp::BitAnd => {
            for i in 0..4 {
                out[i] = a[i] & b[i];
            }
        }
        SimdOp::BitOr => {
            for i in 0..4 {
                out[i] = a[i] | b[i];
            }
        }
        SimdOp::LogicalNot => {
            for i in 0..4 {
                out[i] = if a[i] == 0 { -1 } else { 0 };
            }
        }
        SimdOp::Neg => {
            for i in 0..4 {
                out[i] = a[i].wrapping_neg();
            }
        }
        SimdOp::BitNot => {
            for i in 0..4 {
                out[i] = !a[i];
            }
        }
        SimdOp::Shl => {
            for i in 0..4 {
                out[i] = a[i].wrapping_shl(2);
            }
        }
        SimdOp::Shr => {
            for i in 0..4 {
                out[i] = a[i] >> 2;
            }
        }
        SimdOp::Max => {
            for i in 0..4 {
                out[i] = a[i].max(b[i]);
            }
        }
        SimdOp::Min => {
            for i in 0..4 {
                out[i] = a[i].min(b[i]);
            }
        }
        SimdOp::Abs => {
            for i in 0..4 {
                out[i] = a[i].wrapping_abs();
            }
        }
        SimdOp::Eq => {
            for i in 0..4 {
                out[i] = if a[i] == b[i] { -1 } else { 0 };
            }
        }
        SimdOp::Ne => {
            for i in 0..4 {
                out[i] = if a[i] != b[i] { -1 } else { 0 };
            }
        }
        SimdOp::Lt => {
            for i in 0..4 {
                out[i] = if a[i] < b[i] { -1 } else { 0 };
            }
        }
        SimdOp::Gt => {
            for i in 0..4 {
                out[i] = if a[i] > b[i] { -1 } else { 0 };
            }
        }
        SimdOp::Shuffle => {
            // <2, 1, 0, 3> shuffle from simd_int_capabilities.cpp
            out = [a[2], a[1], a[0], a[3]];
        }
        _ => return None,
    }
    Some(out)
}

pub fn eval_i32x4_any(a: [i32; 4]) -> bool {
    a.iter().any(|&v| v != 0)
}

pub fn eval_i32x4_all(a: [i32; 4]) -> bool {
    a.iter().all(|&v| v != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debugger_magic_state_and_pixel_binary_search() {
        assert!(is_multi_frame_skp(b"Skia Multi-Picture Doc\n\nextra"));
        assert!(!is_multi_frame_skp(b"skiapict"));

        let mut st = DebuggerPlayerState::new();
        st.push_frame(IRect::make_wh(800, 600), 25);
        assert_eq!(st.frame_count(), 1);
        assert_eq!(st.bounds_for_frame(0), Some(IRect::make_wh(800, 600)));
        assert_eq!(st.constrain_frame_command(30, 25), 24);
        assert_eq!(st.constrain_frame_command(10, 25), 10);

        // Simulate pixel turning blue (0xFF0000FF) at command 17 out of 30
        let mut search = PixelSearchState::new(30, 0xFF0000FF);
        while let Some(mid) = search.next_probe() {
            let color = if mid >= 17 { 0xFF0000FF } else { 0xFFFFFFFF };
            search.step(mid, color);
        }
        assert_eq!(search.result(), 17);
    }

    #[test]
    fn base64_data_uri_and_md5_hex() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_png_data_uri(b"abc"), "data:image/png;base64,YWJj");

        let digest = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x00, 0xff, 0x10, 0x20, 0x30, 0x40,
            0x50, 0x60,
        ];
        assert_eq!(format_md5_hex(&digest), "0123456789abcdef00ff102030405060");
    }

    #[test]
    fn gm_runner_and_viewer_slide_resolution() {
        let mut gm = GmRunnerState::new();
        gm.load_known_digest("abc".to_string());
        assert!(!gm.record_digest_is_novel("abc"));
        assert!(gm.record_digest_is_novel("def"));
        assert!(!gm.record_digest_is_novel("def"));

        gm.load_resource("test.png".to_string(), vec![1, 2, 3]);
        assert_eq!(gm.get_resource("test.png"), Some(&[1, 2, 3][..]));
        assert_eq!(gm.get_resource("missing"), None);

        assert!(wasm_context_is_supported_gl(WasmTestBackend::OpenGl));
        assert!(wasm_context_is_supported_mock(WasmTestBackend::Mock));
        assert!(!wasm_context_is_supported_gl(WasmTestBackend::Vulkan));

        assert_eq!(resolve_viewer_slide("PathText"), BuiltinViewerSlide::PathText);
        assert_eq!(
            resolve_viewer_slide("TessellatedWedge"),
            BuiltinViewerSlide::TessellatedWedge
        );
        assert_eq!(resolve_viewer_slide("Other"), BuiltinViewerSlide::Unknown);
    }

    #[test]
    fn simd_capabilities_matrix_and_eval() {
        assert_eq!(
            query_simd_capability(SimdLaneType::Float32x4, SimdOp::Add),
            SimdCapabilityStatus::Good
        );
        assert_eq!(
            query_simd_capability(SimdLaneType::Float32x4, SimdOp::Rsqrt),
            SimdCapabilityStatus::GoodFixed
        );
        assert_eq!(
            query_simd_capability(SimdLaneType::Float32x4, SimdOp::Fma),
            SimdCapabilityStatus::NotAvailableInWasm
        );
        assert_eq!(
            query_simd_capability(SimdLaneType::Int32x4, SimdOp::Div),
            SimdCapabilityStatus::NotApplicable
        );
        assert_eq!(
            query_simd_capability(SimdLaneType::Int32x4, SimdOp::Any),
            SimdCapabilityStatus::GoodFixed
        );

        let sum_f = eval_f32x4_op(SimdOp::Add, SIMD_FLOAT_TEST_VEC1, SIMD_FLOAT_TEST_VEC2).unwrap();
        assert_eq!(sum_f, [10.5, 78.5, 133.5, -44.5]);
        let shuf_f = eval_f32x4_op(SimdOp::Shuffle, SIMD_FLOAT_TEST_VEC1, SIMD_FLOAT_TEST_VEC2).unwrap();
        assert_eq!(shuf_f, [33.0, -22.0, 11.0, -44.0]);

        let max_i = eval_i32x4_op(SimdOp::Max, SIMD_INT_TEST_VEC1, SIMD_INT_TEST_VEC2).unwrap();
        assert_eq!(max_i, [3, 9, 27, 41]);
        assert!(eval_i32x4_any(SIMD_INT_TEST_VEC1));
        assert!(eval_i32x4_all(SIMD_INT_TEST_VEC1));
        assert!(!eval_i32x4_all([1, 0, 2, 3]));
    }
}
