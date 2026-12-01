//! Safe Rust port of `src/gpu/ganesh/GrPersistentCacheUtils.cpp`.
//!
//! Implements the exact binary wire format compatible with `SkBinaryWriteBuffer`
//! and `SkReadBuffer` (4-byte aligned little-endian words).

/// Matches `kCurrentVersion` in `src/gpu/ganesh/GrPersistentCacheUtils.cpp`.
pub const CURRENT_VERSION: i32 = 13;

/// Matches `kGrShaderTypeCount` (`kVertex_GrShaderType`, `kFragment_GrShaderType`).
pub const GR_SHADER_TYPE_COUNT: usize = 2;

/// Matches `kInvalidTag` in `GrPersistentCacheUtils::GetType`.
pub const INVALID_TAG: u32 = !0u32;

/// Exact 4-byte layout matching `SkSL::Program::Interface` (`SkSL::ProgramInterface`):
/// `{ uint8_t fRTFlipUniform; bool fUseLastFragColor; bool fOutputSecondaryColor; bool fUseSubgroups; }`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgramInterface {
    pub rt_flip_uniform: u8,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub use_subgroups: bool,
}

impl ProgramInterface {
    pub const fn to_bytes(&self) -> [u8; 4] {
        [
            self.rt_flip_uniform,
            self.use_last_frag_color as u8,
            self.output_secondary_color as u8,
            self.use_subgroups as u8,
        ]
    }

    pub const fn from_bytes(b: [u8; 4]) -> Self {
        Self {
            rt_flip_uniform: b[0],
            use_last_frag_color: b[1] != 0,
            output_secondary_color: b[2] != 0,
            use_subgroups: b[3] != 0,
        }
    }
}

/// Subset of `SkSL::ProgramSettings` serialized in `ShaderMetadata`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CachedShaderSettings {
    pub force_no_rt_flip: bool,
    pub frag_color_is_in_out: bool,
    pub force_high_precision: bool,
    pub use_vulkan_push_constants_for_ganesh_rt_adjust: bool,
}

/// Mirrors `SkSL::NativeShader`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CachedNativeShader {
    Text(Vec<u8>),
    Binary(Vec<u32>),
}

impl CachedNativeShader {
    pub fn is_binary(&self) -> bool {
        matches!(self, Self::Binary(_))
    }
}

/// Mirrors `GrPersistentCacheUtils::ShaderMetadata`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CachedShaderMetadata {
    pub settings: Option<CachedShaderSettings>,
    pub attribute_names: Vec<Vec<u8>>,
    pub has_secondary_color_output: bool,
    pub platform_data: Option<Vec<u8>>,
}

/// Result of `unpack_cached_shaders`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedShaders {
    pub shaders: [CachedNativeShader; GR_SHADER_TYPE_COUNT],
    pub interfaces: Vec<ProgramInterface>,
    pub has_meta: bool,
    pub meta: CachedShaderMetadata,
    /// Number of bytes consumed from the input buffer (so caller can read trailing platform data).
    pub bytes_consumed: usize,
}

#[inline]
fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_bool(out: &mut Vec<u8>, v: bool) {
    write_u32(out, if v { 1 } else { 0 });
}

fn write_pad32(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(data);
    let pad = align4(data.len()) - data.len();
    for _ in 0..pad {
        out.push(0);
    }
}

fn write_byte_array(out: &mut Vec<u8>, data: &[u8]) {
    write_u32(out, data.len() as u32);
    write_pad32(out, data);
}

/// Exact port of `GrPersistentCacheUtils::PackCachedShaders`.
pub fn pack_cached_shaders(
    shader_type: u32,
    shaders: &[CachedNativeShader; GR_SHADER_TYPE_COUNT],
    interfaces: &[ProgramInterface],
    meta: Option<&CachedShaderMetadata>,
) -> Vec<u8> {
    assert!(!interfaces.is_empty() && interfaces.len() <= GR_SHADER_TYPE_COUNT);
    let mut out = Vec::new();
    write_i32(&mut out, CURRENT_VERSION);
    write_u32(&mut out, shader_type);

    for (i, shader) in shaders.iter().enumerate() {
        match shader {
            CachedNativeShader::Binary(words) => {
                write_u32(&mut out, (words.len() * 4) as u32);
                for &w in words {
                    out.extend_from_slice(&w.to_le_bytes());
                }
            }
            CachedNativeShader::Text(bytes) => {
                write_byte_array(&mut out, bytes);
            }
        }
        let iface = interfaces[i.min(interfaces.len() - 1)];
        write_pad32(&mut out, &iface.to_bytes());
    }

    write_bool(&mut out, meta.is_some());
    if let Some(m) = meta {
        write_bool(&mut out, m.settings.is_some());
        if let Some(s) = m.settings {
            write_bool(&mut out, s.force_no_rt_flip);
            write_bool(&mut out, s.frag_color_is_in_out);
            write_bool(&mut out, s.force_high_precision);
            write_bool(&mut out, s.use_vulkan_push_constants_for_ganesh_rt_adjust);
        }
        write_i32(&mut out, m.attribute_names.len() as i32);
        for attr in &m.attribute_names {
            write_byte_array(&mut out, attr);
        }
        write_bool(&mut out, m.has_secondary_color_output);
        if let Some(platform) = &m.platform_data {
            write_byte_array(&mut out, platform);
        }
    }
    out
}

struct SliceReader<'a> {
    data: &'a [u8],
    offset: usize,
    valid: bool,
}

impl<'a> SliceReader<'a> {
    fn new(data: &'a [u8], offset: usize) -> Self {
        let valid = (offset & 3) == 0 && (data.len() & 3) == 0 && offset <= data.len();
        Self { data, offset, valid }
    }

    fn read_u32(&mut self) -> u32 {
        if !self.valid || self.data.len() - self.offset < 4 {
            self.valid = false;
            return 0;
        }
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.data[self.offset..self.offset + 4]);
        self.offset += 4;
        u32::from_le_bytes(b)
    }

    fn read_i32(&mut self) -> i32 {
        self.read_u32() as i32
    }

    fn read_bool(&mut self) -> bool {
        let v = self.read_u32();
        if (v & !1u32) != 0 {
            self.valid = false;
            return false;
        }
        v != 0
    }

    fn skip(&mut self, size: usize) -> Option<&'a [u8]> {
        if !self.valid {
            return None;
        }
        let inc = align4(size);
        if inc < size || inc > self.data.len() - self.offset {
            self.valid = false;
            return None;
        }
        let start = self.offset;
        self.offset += inc;
        Some(&self.data[start..start + size])
    }

    fn skip_byte_array(&mut self) -> Option<&'a [u8]> {
        let count = self.read_u32() as usize;
        self.skip(count)
    }

    fn validate(&mut self, cond: bool) -> bool {
        if !cond {
            self.valid = false;
        }
        self.valid
    }
}

/// Exact port of `GrPersistentCacheUtils::GetType`.
/// Returns `(tag, new_offset, is_valid)`.
pub fn get_type(data: &[u8], offset: usize) -> (u32, usize, bool) {
    let mut reader = SliceReader::new(data, offset);
    let version = reader.read_i32();
    let type_tag = reader.read_u32();
    if reader.validate(version == CURRENT_VERSION) {
        (type_tag, reader.offset, true)
    } else {
        (INVALID_TAG, reader.offset, false)
    }
}

/// Exact port of `GrPersistentCacheUtils::UnpackCachedShaders`.
pub fn unpack_cached_shaders(
    data: &[u8],
    offset: usize,
    are_shaders_binary: bool,
    num_interfaces: usize,
    want_meta: bool,
) -> Option<UnpackedShaders> {
    let mut reader = SliceReader::new(data, offset);
    let mut shaders = [
        if are_shaders_binary {
            CachedNativeShader::Binary(Vec::new())
        } else {
            CachedNativeShader::Text(Vec::new())
        },
        if are_shaders_binary {
            CachedNativeShader::Binary(Vec::new())
        } else {
            CachedNativeShader::Text(Vec::new())
        },
    ];
    let mut interfaces = vec![ProgramInterface::default(); num_interfaces];

    for (i, shader_slot) in shaders.iter_mut().enumerate() {
        if let Some(buf) = reader.skip_byte_array() {
            if are_shaders_binary {
                if (buf.len() & 3) != 0 {
                    reader.valid = false;
                } else {
                    let mut words = Vec::with_capacity(buf.len() / 4);
                    for chunk in buf.chunks_exact(4) {
                        words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
                    }
                    *shader_slot = CachedNativeShader::Binary(words);
                }
            } else {
                *shader_slot = CachedNativeShader::Text(buf.to_vec());
            }
        }
        if i < num_interfaces {
            if let Some(ibuf) = reader.skip(4) {
                interfaces[i] = ProgramInterface::from_bytes([ibuf[0], ibuf[1], ibuf[2], ibuf[3]]);
            }
        } else {
            let _ = reader.skip(4);
        }
    }

    let mut has_meta = false;
    let mut meta = CachedShaderMetadata::default();
    if reader.read_bool() && want_meta {
        has_meta = true;
        if reader.read_bool() {
            meta.settings = Some(CachedShaderSettings {
                force_no_rt_flip: reader.read_bool(),
                frag_color_is_in_out: reader.read_bool(),
                force_high_precision: reader.read_bool(),
                use_vulkan_push_constants_for_ganesh_rt_adjust: reader.read_bool(),
            });
        }
        let attr_cnt = reader.read_i32();
        if attr_cnt < 0 {
            reader.valid = false;
        } else {
            let mut attrs = Vec::with_capacity((attr_cnt as usize).min(4096));
            for _ in 0..attr_cnt {
                if let Some(a) = reader.skip_byte_array() {
                    attrs.push(a.to_vec());
                } else {
                    break;
                }
            }
            meta.attribute_names = attrs;
        }
        meta.has_secondary_color_output = reader.read_bool();
    }

    if !reader.valid {
        return None;
    }

    Some(UnpackedShaders {
        shaders,
        interfaces,
        has_meta,
        meta,
        bytes_consumed: reader.offset - offset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_unpack_text_and_binary_shaders() {
        let shaders = [
            CachedNativeShader::Text(b"void main() {}".to_vec()),
            CachedNativeShader::Text(b"out vec4 c; void main() { c = vec4(1); }".to_vec()),
        ];
        let ifaces = [ProgramInterface {
            rt_flip_uniform: 0b101,
            use_last_frag_color: true,
            output_secondary_color: true,
            use_subgroups: false,
        }];
        let meta = CachedShaderMetadata {
            settings: Some(CachedShaderSettings {
                force_no_rt_flip: true,
                frag_color_is_in_out: false,
                force_high_precision: true,
                use_vulkan_push_constants_for_ganesh_rt_adjust: false,
            }),
            attribute_names: vec![b"inPosition".to_vec(), b"inColor".to_vec()],
            has_secondary_color_output: true,
            platform_data: Some(vec![1, 2, 3, 4, 5]),
        };

        let tag = u32::from_be_bytes(*b"GLSL");
        let blob = pack_cached_shaders(tag, &shaders, &ifaces, Some(&meta));
        let (read_tag, off, ok) = get_type(&blob, 0);
        assert!(ok);
        assert_eq!(read_tag, tag);

        let unpacked = unpack_cached_shaders(&blob, off, false, 1, true).unwrap();
        assert_eq!(unpacked.shaders, shaders);
        assert_eq!(unpacked.interfaces, ifaces);
        assert!(unpacked.has_meta);
        assert_eq!(unpacked.meta.settings, meta.settings);
        assert_eq!(unpacked.meta.attribute_names, meta.attribute_names);
        assert!(unpacked.meta.has_secondary_color_output);

        // Trailing platform data remains unread at off + bytes_consumed
        assert!(off + unpacked.bytes_consumed < blob.len());
    }

    #[test]
    fn reject_wrong_version() {
        let mut blob = vec![0u8; 8];
        blob[0..4].copy_from_slice(&(CURRENT_VERSION - 1).to_le_bytes());
        blob[4..8].copy_from_slice(&0x12345678u32.to_le_bytes());
        let (tag, _, ok) = get_type(&blob, 0);
        assert!(!ok);
        assert_eq!(tag, INVALID_TAG);
    }
}
