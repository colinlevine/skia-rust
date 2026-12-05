//! Safe Rust port of `modules/skplaintexteditor/src/word_boundaries.cpp`.
//!
//! Converts `SkUnicode::getWords` byte-offset positions into a per-byte boolean mask
//! matching `GetUtf8WordBoundaries(const char*, size_t, const char*)`.

/// Builds a `byte_count`-length boolean mask where `mask[pos] == true` for each valid
/// word-boundary byte offset `pos < byte_count`.
///
/// Returns an empty `Vec` if `byte_count == 0`.
pub fn build_word_boundary_mask(byte_count: usize, positions: &[usize]) -> Vec<bool> {
    if byte_count == 0 {
        return Vec::new();
    }
    let mut result = vec![false; byte_count];
    for &pos in positions {
        if pos < byte_count {
            result[pos] = true;
        }
    }
    result
}

/// Populates a pre-allocated byte mask (`out.len() == byte_count`) with `0` or `1`
/// for each UTF-8 byte offset.
pub fn fill_word_boundary_mask(positions: &[usize], out: &mut [u8]) {
    out.fill(0);
    let len = out.len();
    for &pos in positions {
        if pos < len {
            out[pos] = 1;
        }
    }
}

/// Orchestrates UTF-8 word boundary computation using a host `SkUnicode::getWords` callback.
///
/// `fetch_positions` should return `Some(positions)` on success or `None` if `SkUnicode`
/// is unavailable or `getWords` failed.
pub fn compute_utf8_word_boundaries<F>(byte_count: usize, fetch_positions: F) -> Vec<bool>
where
    F: FnOnce() -> Option<Vec<usize>>,
{
    let Some(positions) = fetch_positions() else {
        return Vec::new();
    };
    if byte_count == 0 {
        return Vec::new();
    }
    build_word_boundary_mask(byte_count, &positions)
}

/// Finds the previous word boundary strictly before `text_byte_index` (assuming `text_byte_index > 0`).
/// Matches `Editor::Movement::kWordLeft` inner loop in `editor.cpp`.
pub fn word_left_index(mut text_byte_index: usize, word_boundaries: &[u8]) -> usize {
    if text_byte_index == 0 {
        return 0;
    }
    loop {
        text_byte_index -= 1;
        if text_byte_index == 0 || word_boundaries.get(text_byte_index).copied().unwrap_or(0) != 0 {
            break;
        }
    }
    text_byte_index
}

/// Finds the next word boundary strictly after `text_byte_index` (up to `text_len`).
/// Matches `Editor::Movement::kWordRight` inner loop in `editor.cpp`.
pub fn word_right_index(mut text_byte_index: usize, text_len: usize, word_boundaries: &[u8]) -> usize {
    if text_byte_index >= text_len {
        return text_len;
    }
    loop {
        text_byte_index += 1;
        if text_byte_index >= text_len
            || word_boundaries.get(text_byte_index).copied().unwrap_or(0) != 0
        {
            break;
        }
    }
    text_byte_index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_mask_from_positions() {
        let mask = build_word_boundary_mask(11, &[0, 5, 6, 11]);
        assert_eq!(mask.len(), 11);
        assert!(mask[0]);
        assert!(!mask[1]);
        assert!(mask[5]);
        assert!(mask[6]);
        assert!(!mask[10]);

        assert!(build_word_boundary_mask(0, &[0]).is_empty());
    }

    #[test]
    fn compute_orchestration_handles_failure_and_empty() {
        assert!(compute_utf8_word_boundaries(10, || None).is_empty());
        assert!(compute_utf8_word_boundaries(0, || Some(vec![0])).is_empty());

        let m = compute_utf8_word_boundaries(5, || Some(vec![0, 3]));
        assert_eq!(m, vec![true, false, false, true, false]);
    }

    #[test]
    fn word_left_and_right_navigation() {
        // "hello world" -> word starts at 0, 5, 6
        let mut mask = vec![0u8; 11];
        fill_word_boundary_mask(&[0, 5, 6], &mut mask);

        assert_eq!(word_right_index(0, 11, &mask), 5);
        assert_eq!(word_right_index(5, 11, &mask), 6);
        assert_eq!(word_right_index(6, 11, &mask), 11);
        assert_eq!(word_right_index(11, 11, &mask), 11);

        assert_eq!(word_left_index(11, &mask), 6);
        assert_eq!(word_left_index(6, &mask), 5);
        assert_eq!(word_left_index(5, &mask), 0);
        assert_eq!(word_left_index(0, &mask), 0);
    }
}
