//! Safe Rust implementation of `SkSL::ErrorReporter` (`src/sksl/SkSLErrorReporter.h` &
//! `src/sksl/SkSLErrorReporter.cpp`).

use crate::position::Position;

/// Mirrors `SkSL::Compiler::POISON_TAG`.
pub const POISON_TAG: &str = "<POISON>";

/// Returns `true` if an error message should be counted and forwarded to `handleError`.
///
/// Matches `ErrorReporter::error` in `src/sksl/SkSLErrorReporter.cpp`, which suppresses
/// cascading diagnostics containing `<POISON>`.
#[inline]
pub fn should_report_error(msg: &str) -> bool {
    !msg.contains(POISON_TAG)
}

/// Safe Rust counterpart to `SkSL::ErrorReporter`.
pub trait ErrorReporter {
    fn handle_error(&mut self, msg: &str, pos: Position);
}

/// Concrete error reporter capturing formatted diagnostics in memory.
#[derive(Clone, Debug, Default)]
pub struct StringErrorReporter {
    source: String,
    error_count: i32,
    messages: Vec<(Position, String)>,
}

impl StringErrorReporter {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn set_source(&mut self, source: impl Into<String>) {
        self.source = source.into();
    }

    #[inline]
    pub fn source(&self) -> &str {
        &self.source
    }

    #[inline]
    pub fn error_count(&self) -> i32 {
        self.error_count
    }

    #[inline]
    pub fn reset_error_count(&mut self) {
        self.error_count = 0;
        self.messages.clear();
    }

    #[inline]
    pub fn messages(&self) -> &[(Position, String)] {
        &self.messages
    }

    pub fn error(&mut self, pos: Position, msg: &str) {
        if !should_report_error(msg) {
            return;
        }
        self.error_count += 1;
        self.handle_error(msg, pos);
    }
}

impl ErrorReporter for StringErrorReporter {
    fn handle_error(&mut self, msg: &str, pos: Position) {
        self.messages.push((pos, msg.to_owned()));
    }
}
