//! Safe Rust port of `src/pdf/SkClusterator.cpp`.
//!
//! Iterates over m-to-n glyph-to-character clusters produced by HarfBuzz.

/// Returns `true` if `clusters` has more than one element and is monotonically
/// non-increasing down to zero (with `clusters[0] != 0` and `clusters.last() == 0`).
///
/// This matches PDF's `"ReversedChars"` heuristic for RTL text.
pub fn is_reversed(clusters: &[u32]) -> bool {
    let count = clusters.len();
    if count < 2 || clusters[0] == 0 || clusters[count - 1] != 0 {
        return false;
    }
    for i in 0..(count - 1) {
        if clusters[i + 1] > clusters[i] {
            return false;
        }
    }
    true
}

/// Information for a single glyph cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClusterInfo {
    /// Byte offset into the UTF-8 text buffer (valid only when `has_text` is true).
    pub text_offset: u32,
    /// Byte length of this cluster's UTF-8 text slice.
    pub text_byte_len: u32,
    /// Starting glyph index in the run.
    pub glyph_index: u32,
    /// Number of glyphs belonging to this cluster.
    pub glyph_count: u32,
    /// Whether `text_offset` refers to valid UTF-8 text.
    pub has_text: bool,
}

/// Advances cluster iteration by one step, updating `*current_glyph_index`.
///
/// Returns `None` once `*current_glyph_index >= glyph_count`.
pub fn next_cluster(
    clusters: Option<&[u32]>,
    has_utf8_text: bool,
    glyph_count: u32,
    text_byte_length: u32,
    current_glyph_index: &mut u32,
) -> Option<ClusterInfo> {
    if *current_glyph_index >= glyph_count {
        return None;
    }
    let clusters = match (clusters, has_utf8_text) {
        (Some(c), true) => c,
        _ => {
            let idx = *current_glyph_index;
            *current_glyph_index += 1;
            return Some(ClusterInfo {
                text_offset: 0,
                text_byte_len: 0,
                glyph_index: idx,
                glyph_count: 1,
                has_text: false,
            });
        }
    };

    let cluster_glyph_index = *current_glyph_index;
    let cluster = clusters[cluster_glyph_index as usize];
    loop {
        *current_glyph_index += 1;
        if *current_glyph_index >= glyph_count
            || cluster != clusters[*current_glyph_index as usize]
        {
            break;
        }
    }
    let cluster_glyph_count = *current_glyph_index - cluster_glyph_index;
    let mut cluster_end = text_byte_length;
    for &c in clusters.iter().take(glyph_count as usize) {
        if c > cluster && c < cluster_end {
            cluster_end = c;
        }
    }
    let cluster_len = cluster_end - cluster;
    Some(ClusterInfo {
        text_offset: cluster,
        text_byte_len: cluster_len,
        glyph_index: cluster_glyph_index,
        glyph_count: cluster_glyph_count,
        has_text: true,
    })
}

/// Stateful safe Rust cluster iterator matching `SkClusterator`.
pub struct Clusterator<'a> {
    clusters: Option<&'a [u32]>,
    utf8_text: Option<&'a [u8]>,
    glyph_count: u32,
    reversed_chars: bool,
    current_glyph_index: u32,
}

impl<'a> Clusterator<'a> {
    pub fn new(
        clusters: Option<&'a [u32]>,
        utf8_text: Option<&'a [u8]>,
        glyph_count: u32,
    ) -> Self {
        let reversed_chars = clusters
            .map(|c| is_reversed(&c[..c.len().min(glyph_count as usize)]))
            .unwrap_or(false);
        Self {
            clusters,
            utf8_text,
            glyph_count,
            reversed_chars,
            current_glyph_index: 0,
        }
    }

    pub fn glyph_count(&self) -> u32 {
        self.glyph_count
    }

    pub fn reversed_chars(&self) -> bool {
        self.reversed_chars
    }

    pub fn next_item(&mut self) -> Option<ClusterInfo> {
        let text_len = self.utf8_text.map(|t| t.len() as u32).unwrap_or(0);
        next_cluster(
            self.clusters,
            self.utf8_text.is_some(),
            self.glyph_count,
            text_len,
            &mut self.current_glyph_index,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_reversed() {
        assert!(!is_reversed(&[]));
        assert!(!is_reversed(&[0]));
        assert!(!is_reversed(&[0, 1, 2]));
        assert!(!is_reversed(&[3, 2, 1])); // does not end at 0
        assert!(!is_reversed(&[3, 1, 2, 0])); // not monotonic
        assert!(is_reversed(&[3, 2, 2, 1, 0]));
        assert!(is_reversed(&[1, 0]));
    }

    #[test]
    fn test_clusters_mixed_rtl_ltr() {
        // Matches DEF_TEST(SkPDF_Clusterator) in PDFPrimitivesTest.cpp
        let clusters = [3u32, 2, 2, 1, 0, 4, 4, 7, 6, 6, 5];
        let text = b"abcdefgh";
        let mut iter = Clusterator::new(Some(&clusters), Some(text), clusters.len() as u32);
        assert!(!iter.reversed_chars());

        let expected = [
            (3, 1, 0, 1),
            (2, 1, 1, 2),
            (1, 1, 3, 1),
            (0, 1, 4, 1),
            (4, 1, 5, 2),
            (7, 1, 7, 1),
            (6, 1, 8, 2),
            (5, 1, 10, 1),
        ];
        for (off, len, gidx, gcnt) in expected {
            let c = iter.next_item().unwrap();
            assert!(c.has_text);
            assert_eq!((c.text_offset, c.text_byte_len, c.glyph_index, c.glyph_count), (off, len, gidx, gcnt));
        }
        assert!(iter.next_item().is_none());
    }

    #[test]
    fn test_clusters_multibyte_utf8() {
        let clusters = [0u32, 1, 4, 5, 6];
        let text = "Ha\u{030A}llo".as_bytes();
        let mut iter = Clusterator::new(Some(&clusters), Some(text), clusters.len() as u32);
        let expected = [
            (0, 1, 0, 1),
            (1, 3, 1, 1),
            (4, 1, 2, 1),
            (5, 1, 3, 1),
            (6, 1, 4, 1),
        ];
        for (off, len, gidx, gcnt) in expected {
            let c = iter.next_item().unwrap();
            assert_eq!((c.text_offset, c.text_byte_len, c.glyph_index, c.glyph_count), (off, len, gidx, gcnt));
        }
        assert!(iter.next_item().is_none());
    }

    #[test]
    fn test_clusters_without_text() {
        let mut iter = Clusterator::new(None, None, 3);
        assert!(!iter.reversed_chars());
        for i in 0..3u32 {
            let c = iter.next_item().unwrap();
            assert!(!c.has_text);
            assert_eq!(c.glyph_index, i);
            assert_eq!(c.glyph_count, 1);
        }
        assert!(iter.next_item().is_none());
    }
}
