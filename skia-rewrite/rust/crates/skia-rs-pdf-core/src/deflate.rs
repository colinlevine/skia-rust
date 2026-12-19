//! Safe Rust buffering/state machine for `src/pdf/SkDeflate.cpp`.
//!
//! Actual DEFLATE compression is performed by `third_party/zlib` across the
//! C++ bridge callback so compressed output bytes remain 100% bit-identical.

pub const INPUT_BUFFER_SIZE: usize = 4096;
pub const OUTPUT_BUFFER_SIZE: usize = 4224;

/// Window bits argument for `deflateInit2`: `0x1F` for gzip, `0x0F` for zlib.
#[inline]
pub fn window_bits(gzip: bool) -> i32 {
    if gzip {
        0x1F
    } else {
        0x0F
    }
}

/// Safe Rust input buffer and byte counter for `SkDeflateWStream`.
pub struct DeflateBuffer {
    in_buffer: [u8; INPUT_BUFFER_SIZE],
    in_buffer_len: usize,
    total_in: usize,
    active: bool,
    compression_level: i32,
    gzip: bool,
}

impl DeflateBuffer {
    pub fn new(has_output: bool, compression_level: i32, gzip: bool) -> Self {
        Self {
            in_buffer: [0u8; INPUT_BUFFER_SIZE],
            in_buffer_len: 0,
            total_in: 0,
            active: has_output,
            compression_level,
            gzip,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn compression_level(&self) -> i32 {
        self.compression_level
    }

    pub fn window_bits(&self) -> i32 {
        window_bits(self.gzip)
    }

    /// Buffers input bytes, invoking `flush_chunk` with full 4096-byte chunks
    /// matching `SkDeflateWStream::write` identically.
    pub fn write<F>(&mut self, mut data: &[u8], mut flush_chunk: F) -> bool
    where
        F: FnMut(&[u8]),
    {
        if !self.active {
            return false;
        }
        while !data.is_empty() {
            if self.in_buffer_len == 0 && data.len() >= INPUT_BUFFER_SIZE {
                flush_chunk(&data[..INPUT_BUFFER_SIZE]);
                self.total_in += INPUT_BUFFER_SIZE;
                data = &data[INPUT_BUFFER_SIZE..];
                continue;
            }
            let space = INPUT_BUFFER_SIZE - self.in_buffer_len;
            let to_copy = data.len().min(space);
            self.in_buffer[self.in_buffer_len..self.in_buffer_len + to_copy]
                .copy_from_slice(&data[..to_copy]);
            self.in_buffer_len += to_copy;
            data = &data[to_copy..];

            if self.in_buffer_len == INPUT_BUFFER_SIZE {
                flush_chunk(&self.in_buffer[..INPUT_BUFFER_SIZE]);
                self.total_in += INPUT_BUFFER_SIZE;
                self.in_buffer_len = 0;
            }
        }
        true
    }

    /// Flushes remaining buffered bytes via `finish_chunk` and marks the stream
    /// finalized. Subsequent calls to `finalize` return `false` (no-op).
    pub fn finalize<F>(&mut self, mut finish_chunk: F) -> bool
    where
        F: FnMut(&[u8]),
    {
        if !self.active {
            return false;
        }
        finish_chunk(&self.in_buffer[..self.in_buffer_len]);
        self.total_in += self.in_buffer_len;
        self.in_buffer_len = 0;
        self.active = false;
        true
    }

    /// Total uncompressed bytes accepted by `write()`, matching
    /// `zStream.total_in + fInBufferIndex`.
    pub fn bytes_written(&self) -> usize {
        self.total_in + self.in_buffer_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deflate_buffer_chunking_and_finalize() {
        let mut buf = DeflateBuffer::new(true, -1, false);
        assert_eq!(buf.window_bits(), 0x0F);
        assert_eq!(buf.compression_level(), -1);

        let mut chunks: Vec<usize> = Vec::new();
        let data = vec![0xABu8; 9000];
        assert!(buf.write(&data[..1000], |c| chunks.push(c.len())));
        assert!(chunks.is_empty());
        assert_eq!(buf.bytes_written(), 1000);

        assert!(buf.write(&data[1000..], |c| chunks.push(c.len())));
        assert_eq!(chunks, vec![4096, 4096]);
        assert_eq!(buf.bytes_written(), 9000);

        let mut final_chunk = Vec::new();
        assert!(buf.finalize(|c| final_chunk.extend_from_slice(c)));
        assert_eq!(final_chunk.len(), 9000 - 8192);
        assert_eq!(buf.bytes_written(), 9000);

        // Subsequent finalize and write are rejected/no-op
        assert!(!buf.finalize(|_| panic!("should not flush twice")));
        assert!(!buf.write(b"more", |_| panic!("should not write after finalize")));
    }

    #[test]
    fn test_deflate_buffer_inactive() {
        let mut buf = DeflateBuffer::new(false, 6, true);
        assert_eq!(buf.window_bits(), 0x1F);
        assert!(!buf.write(b"FOO", |_| panic!("inactive")));
        assert!(!buf.finalize(|_| panic!("inactive")));
        assert_eq!(buf.bytes_written(), 0);
    }

    #[test]
    fn test_deflate_buffer_zero_copy_fast_path_parity() {
        let data: Vec<u8> = (0..13_579usize).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
        let collect = |step: usize| -> (Vec<Vec<u8>>, Vec<u8>) {
            let mut buf = DeflateBuffer::new(true, -1, false);
            let mut flushed = Vec::new();
            for chunk in data.chunks(step) {
                assert!(buf.write(chunk, |c| flushed.push(c.to_vec())));
            }
            let mut tail = Vec::new();
            assert!(buf.finalize(|c| tail.extend_from_slice(c)));
            assert_eq!(buf.bytes_written(), data.len());
            (flushed, tail)
        };
        let baseline = collect(1000);
        for step in [1usize, 3072, 4096, 8192, data.len()] {
            assert_eq!(collect(step), baseline, "mismatch for step={step}");
        }
    }
}
