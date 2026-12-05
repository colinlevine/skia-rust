//! Safe Rust port of `modules/skplaintexteditor/src/stringslice.cpp`.
//!
//! Provides both:
//! - In-place buffer algorithms (`round_capacity`, `insert_in_place`, `remove_in_place`)
//!   called across FFI by C++ `SkPlainTextEditor::StringSlice`.
//! - A self-contained safe Rust [`StringSlice`] with identical 16-byte capacity rounding
//!   and mutation semantics.

/// Capacity alignment shift: round up to multiple of `1 << 4 == 16` bytes.
pub const CAPACITY_ALIGN_BITS: u32 = 4;
pub const CAPACITY_ALIGN: usize = 1usize << CAPACITY_ALIGN_BITS;

/// Rounds `size` up to the next multiple of 16 bytes (`0` maps to `0`).
/// Matches `StringSlice::realloc` in `stringslice.cpp`.
#[inline]
pub const fn round_capacity(size: usize) -> usize {
    if size == 0 {
        0
    } else {
        (((size - 1) >> CAPACITY_ALIGN_BITS) + 1) << CAPACITY_ALIGN_BITS
    }
}

/// Computes `(clamped_offset, new_len)` for an insert operation.
#[inline]
pub const fn compute_insert_plan(cur_len: usize, offset: usize, insert_len: usize) -> (usize, usize) {
    let clamped = if offset < cur_len { offset } else { cur_len };
    (clamped, cur_len + insert_len)
}

/// Inserts `length` bytes into `buf` (which must have `buf.len() >= *cur_len + length`) at
/// `offset` (clamped to `*cur_len`).
///
/// If `text` is `Some(src)`, copies `src[..length]` into the gap; if `None`, zero-fills the gap.
/// Matches `StringSlice::insert` in `stringslice.cpp`.
pub fn insert_in_place(
    buf: &mut [u8],
    cur_len: &mut usize,
    offset: usize,
    text: Option<&[u8]>,
    length: usize,
) {
    if length == 0 {
        return;
    }
    let len = *cur_len;
    let clamped_offset = offset.min(len);
    let new_len = len + length;
    assert!(buf.len() >= new_len);

    if clamped_offset != len {
        buf.copy_within(clamped_offset..len, clamped_offset + length);
    }
    match text {
        Some(src) => {
            assert!(src.len() >= length);
            buf[clamped_offset..clamped_offset + length].copy_from_slice(&src[..length]);
        }
        None => {
            buf[clamped_offset..clamped_offset + length].fill(0);
        }
    }
    *cur_len = new_len;
}

/// Removes up to `length` bytes starting at `offset` from `buf[..*cur_len]`.
/// Matches `StringSlice::remove` in `stringslice.cpp`.
pub fn remove_in_place(buf: &mut [u8], cur_len: &mut usize, offset: usize, length: usize) {
    let len = *cur_len;
    if length == 0 || offset >= len {
        return;
    }
    let remove_len = length.min(len - offset);
    if offset + remove_len < len {
        buf.copy_within(offset + remove_len..len, offset);
    }
    *cur_len = len - remove_len;
}

/// Lightweight modifiable byte buffer matching `SkPlainTextEditor::StringSlice`.
/// Not NUL-terminated; rounds capacity up to multiples of 16 bytes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StringSlice {
    buf: Vec<u8>,
    len: usize,
}

impl StringSlice {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: Vec::new(),
            len: 0,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut s = Self::new();
        s.insert(0, Some(bytes), bytes.len());
        s
    }

    pub fn from_str_bytes(s: &str) -> Self {
        Self::from_bytes(s.as_bytes())
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn reserve(&mut self, size: usize) {
        if size > self.buf.len() {
            self.realloc(size);
        }
    }

    pub fn shrink(&mut self) {
        self.realloc(self.len);
    }

    pub fn realloc(&mut self, size: usize) {
        let new_cap = round_capacity(size);
        debug_assert_eq!(new_cap % CAPACITY_ALIGN, 0);
        debug_assert!(new_cap >= size);
        debug_assert!(new_cap >= self.len);
        self.buf.resize(new_cap, 0);
        if new_cap == 0 {
            self.buf.shrink_to_fit();
        }
    }

    pub fn insert(&mut self, offset: usize, text: Option<&[u8]>, length: usize) {
        if length == 0 {
            return;
        }
        let (_, new_len) = compute_insert_plan(self.len, offset, length);
        self.reserve(new_len);
        insert_in_place(&mut self.buf, &mut self.len, offset, text, length);
    }

    pub fn remove(&mut self, offset: usize, length: usize) {
        remove_in_place(&mut self.buf, &mut self.len, offset, length);
    }

    pub fn assign_copy(&mut self, other: &Self) {
        self.len = 0;
        if !other.is_empty() {
            self.insert(0, Some(other.as_bytes()), other.len());
        }
    }

    pub fn take(&mut self) -> Self {
        let out = Self {
            buf: std::mem::take(&mut self.buf),
            len: self.len,
        };
        self.len = 0;
        out
    }
}

impl Clone for StringSlice {
    fn clone(&self) -> Self {
        Self::from_bytes(self.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_capacity_multiples_of_16() {
        assert_eq!(round_capacity(0), 0);
        assert_eq!(round_capacity(1), 16);
        assert_eq!(round_capacity(15), 16);
        assert_eq!(round_capacity(16), 16);
        assert_eq!(round_capacity(17), 32);
        assert_eq!(round_capacity(32), 32);
        assert_eq!(round_capacity(33), 48);
    }

    #[test]
    fn insert_remove_shrink_and_null_zero_fill() {
        let mut s = StringSlice::new();
        assert_eq!(s.len(), 0);
        assert_eq!(s.capacity(), 0);

        s.insert(0, Some(b"hello"), 5);
        assert_eq!(s.as_bytes(), b"hello");
        assert_eq!(s.capacity(), 16);

        // Insert at clamped out-of-range offset appends at end
        s.insert(999, Some(b" world"), 6);
        assert_eq!(s.as_bytes(), b"hello world");

        // Insert in middle
        s.insert(5, Some(b", rust"), 6);
        assert_eq!(s.as_bytes(), b"hello, rust world");
        assert_eq!(s.len(), 17);
        assert_eq!(s.capacity(), 32);

        // Remove middle
        s.remove(5, 6);
        assert_eq!(s.as_bytes(), b"hello world");
        assert_eq!(s.len(), 11);
        assert_eq!(s.capacity(), 32);

        // Shrink brings capacity back to 16
        s.shrink();
        assert_eq!(s.capacity(), 16);
        assert_eq!(s.as_bytes(), b"hello world");

        // Remove beyond end clamps cleanly
        s.remove(5, 100);
        assert_eq!(s.as_bytes(), b"hello");

        // Zero-fill insert (null pointer in C++)
        s.insert(2, None, 3);
        assert_eq!(s.as_bytes(), b"he\0\0\0llo");

        // Remove all and shrink to 0
        s.remove(0, 8);
        assert!(s.is_empty());
        s.shrink();
        assert_eq!(s.capacity(), 0);
    }

    #[test]
    fn move_and_copy_assign() {
        let mut a = StringSlice::from_str_bytes("alpha");
        let b = a.clone();
        assert_eq!(b.as_bytes(), b"alpha");

        let mut c = StringSlice::from_str_bytes("longer string here");
        c.assign_copy(&b);
        assert_eq!(c.as_bytes(), b"alpha");
        assert!(c.capacity() >= 16);

        let moved = a.take();
        assert_eq!(moved.as_bytes(), b"alpha");
        assert_eq!(a.len(), 0);
        assert_eq!(a.capacity(), 0);
    }
}
