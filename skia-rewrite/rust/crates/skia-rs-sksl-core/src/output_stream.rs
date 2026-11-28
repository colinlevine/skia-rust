//! Safe Rust implementation of `SkSL::OutputStream` and `SkSL::StringStream`
//! (`src/sksl/SkSLOutputStream.h`, `SkSLOutputStream.cpp`, `SkSLStringStream.h`).

/// Safe Rust counterpart to `SkSL::OutputStream`.
pub trait OutputStream {
    fn is_valid(&self) -> bool {
        true
    }

    fn write8(&mut self, b: u8);

    fn write16(&mut self, i: u16) {
        self.write8((i & 0xFF) as u8);
        self.write8(((i >> 8) & 0xFF) as u8);
    }

    fn write32(&mut self, i: u32) {
        self.write8((i & 0xFF) as u8);
        self.write8(((i >> 8) & 0xFF) as u8);
        self.write8(((i >> 16) & 0xFF) as u8);
        self.write8(((i >> 24) & 0xFF) as u8);
    }

    fn write_bytes(&mut self, data: &[u8]);

    fn write_text(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    fn write_string(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }
}

/// Safe Rust counterpart to `SkSL::StringStream`.
#[derive(Clone, Debug, Default)]
pub struct StringStream {
    buffer: Vec<u8>,
}

impl StringStream {
    #[inline]
    pub fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buffer
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buffer).unwrap_or("")
    }

    #[inline]
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
}

impl OutputStream for StringStream {
    fn write8(&mut self, b: u8) {
        self.buffer.push(b);
    }

    fn write_bytes(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
    }
}

/// Matches `SkSL::write_stringstream(const StringStream& s, OutputStream& out)`.
#[inline]
pub fn write_stringstream(s: &StringStream, out: &mut dyn OutputStream) {
    out.write_bytes(s.as_bytes());
}
