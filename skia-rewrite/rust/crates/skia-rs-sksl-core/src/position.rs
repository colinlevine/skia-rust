//! Safe Rust implementation of `SkSL::Position` (`src/sksl/SkSLPosition.cpp`).

/// Represents a byte range within SkSL source code, matching `SkSL::Position`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Position {
    start_offset: i32,
    length: u8,
}

impl Position {
    pub const MAX_OFFSET: i32 = 0x7F_FFFF;

    #[inline]
    pub const fn invalid() -> Self {
        Self {
            start_offset: -1,
            length: 0,
        }
    }

    #[inline]
    pub const fn range(start_offset: i32, end_offset: i32) -> Self {
        debug_assert!(start_offset <= end_offset);
        debug_assert!(start_offset <= Self::MAX_OFFSET);
        let len = end_offset - start_offset;
        Self {
            start_offset,
            length: if len <= 0xFF { len as u8 } else { 0xFF },
        }
    }

    #[inline]
    pub const fn valid(self) -> bool {
        self.start_offset != -1
    }

    #[inline]
    pub const fn start_offset(self) -> i32 {
        debug_assert!(self.valid());
        self.start_offset
    }

    #[inline]
    pub const fn end_offset(self) -> i32 {
        debug_assert!(self.valid());
        self.start_offset + self.length as i32
    }

    #[inline]
    pub const fn range_through(self, end: Self) -> Self {
        if self.start_offset == -1 || end.start_offset == -1 {
            return self;
        }
        Self::range(self.start_offset(), end.end_offset())
    }

    #[inline]
    pub const fn after(self) -> Self {
        let end = self.end_offset();
        Self::range(end, end + 1)
    }

    /// Computes the 1-based line number for `start_offset` within `source`, matching
    /// `Position::line(std::string_view source)` in `src/sksl/SkSLPosition.cpp`.
    ///
    /// Returns `-1` if `start_offset == -1` or `source` is `None`.
    pub fn line(self, source: Option<&[u8]>) -> i32 {
        if self.start_offset == -1 {
            return -1;
        }
        let Some(bytes) = source else {
            return -1;
        };
        if self.start_offset < 0 {
            return -1;
        }
        let offset = (self.start_offset as usize).min(bytes.len());
        let mut line = 1i32;
        for &b in &bytes[..offset] {
            if b == b'\n' {
                line += 1;
            }
        }
        line
    }
}

impl Default for Position {
    #[inline]
    fn default() -> Self {
        Self::invalid()
    }
}

/// Computes the 1-based line number directly from raw offset + optional source slice.
#[inline]
pub fn position_line(start_offset: i32, source: Option<&[u8]>) -> i32 {
    if start_offset == -1 {
        return -1;
    }
    Position {
        start_offset,
        length: 0,
    }
    .line(source)
}
