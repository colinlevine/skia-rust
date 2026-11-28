//! Safe Rust implementation of `SkSL::SampleUsage` (`src/sksl/SkSLSampleUsage.cpp` &
//! `include/private/SkSLSampleUsage.h`).

/// Discriminants matching `SkSL::SampleUsage::Kind` in `include/private/SkSLSampleUsage.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SampleUsageKind {
    None = 0,
    PassThrough = 1,
    UniformMatrix = 2,
    FragCoord = 3,
    Explicit = 4,
}

impl SampleUsageKind {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::PassThrough),
            2 => Some(Self::UniformMatrix),
            3 => Some(Self::FragCoord),
            4 => Some(Self::Explicit),
            _ => None,
        }
    }
}

/// Represents how a child fragment processor/shader is sampled by its parent.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SampleUsage {
    pub kind: SampleUsageKind,
    pub has_perspective: bool,
}

impl Default for SampleUsage {
    #[inline]
    fn default() -> Self {
        Self {
            kind: SampleUsageKind::None,
            has_perspective: false,
        }
    }
}

impl SampleUsage {
    pub const MATRIX_UNIFORM_NAME: &'static str = "matrix";

    #[inline]
    pub const fn new(kind: SampleUsageKind, has_perspective: bool) -> Self {
        debug_assert!(matches!(kind, SampleUsageKind::UniformMatrix) || !has_perspective);
        Self {
            kind,
            has_perspective,
        }
    }

    #[inline]
    pub const fn uniform_matrix(has_perspective: bool) -> Self {
        Self::new(SampleUsageKind::UniformMatrix, has_perspective)
    }

    #[inline]
    pub const fn explicit() -> Self {
        Self::new(SampleUsageKind::Explicit, false)
    }

    #[inline]
    pub const fn pass_through() -> Self {
        Self::new(SampleUsageKind::PassThrough, false)
    }

    #[inline]
    pub const fn frag_coord() -> Self {
        Self::new(SampleUsageKind::FragCoord, false)
    }

    #[inline]
    pub const fn is_sampled(self) -> bool {
        !matches!(self.kind, SampleUsageKind::None)
    }

    #[inline]
    pub const fn is_pass_through(self) -> bool {
        matches!(self.kind, SampleUsageKind::PassThrough)
    }

    #[inline]
    pub const fn is_explicit(self) -> bool {
        matches!(self.kind, SampleUsageKind::Explicit)
    }

    #[inline]
    pub const fn is_uniform_matrix(self) -> bool {
        matches!(self.kind, SampleUsageKind::UniformMatrix)
    }

    #[inline]
    pub const fn is_frag_coord(self) -> bool {
        matches!(self.kind, SampleUsageKind::FragCoord)
    }

    /// Exact port of `SampleUsage::merge(const SampleUsage& other)` in
    /// `src/sksl/SkSLSampleUsage.cpp`.
    pub fn merge(&mut self, other: Self) -> Self {
        debug_assert!(
            !matches!(self.kind, SampleUsageKind::UniformMatrix)
                && !matches!(other.kind, SampleUsageKind::UniformMatrix)
        );
        if other.kind > self.kind {
            self.kind = other.kind;
        }
        *self
    }
}
