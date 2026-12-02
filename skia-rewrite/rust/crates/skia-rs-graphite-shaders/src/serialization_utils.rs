//! Safe Rust port of `src/gpu/graphite/SerializationUtils.cpp`.
//!
//! Implements the exact binary wire format (version 3, magic `"skiapipe"`, end tag `'end '`) for
//! serializing/deserializing `GraphicsPipelineDesc` + `RenderPassDesc` and inspecting serialized
//! blobs for external texture formats or immutable external samplers.

use crate::paint_params_key::{encode_data_size, is_serializable, SnippetLookup, EMBEDDED_DATA_SIZE_LIMIT};
use crate::types::{
    LOAD_OP_COUNT, NUM_RENDER_STEPS, STORE_OP_COUNT, TEXTURE_FORMAT_COUNT,
    TEXTURE_FORMAT_EXTERNAL, TEXTURE_FORMAT_UNSUPPORTED,
};

pub const CURRENT_VERSION: u32 = 3;
pub const MAGIC: [u8; 8] = *b"skiapipe";
pub const BLOB_END_TAG: u32 = four_byte_tag(b'e', b'n', b'd', b' ');

#[inline]
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

/// Exact port of `is_valid_samplecount` in `SerializationUtils.cpp`.
#[inline]
pub const fn is_valid_sample_count(sample_count: u32) -> bool {
    sample_count.is_power_of_two() && sample_count >= 1 && sample_count <= 16
}

/// Wire-level representation of `skgpu::graphite::AttachmentDesc`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SerializedAttachmentDesc {
    pub format: u8,
    pub load_op: u8,
    pub store_op: u8,
    pub sample_count: u8,
}

/// Wire-level representation of `skgpu::graphite::RenderPassDesc` (serializable fields).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SerializedRenderPassDesc {
    pub color_attachment: SerializedAttachmentDesc,
    pub color_resolve_attachment: SerializedAttachmentDesc,
    pub depth_stencil_attachment: SerializedAttachmentDesc,
    pub write_swizzle_key: u16,
    pub sample_count: u8,
}

/// Wire-level representation of `(GraphicsPipelineDesc, RenderPassDesc)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SerializedPipelineDesc {
    pub render_step_id: u32,
    pub paint_key: Vec<i32>,
    pub render_pass: SerializedRenderPassDesc,
}

struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn position(&self) -> usize {
        self.pos
    }

    fn len(&self) -> usize {
        self.buf.len()
    }

    fn is_at_end(&self) -> bool {
        self.pos == self.buf.len()
    }

    fn read_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos.checked_add(n)? > self.buf.len() {
            return None;
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }

    fn skip(&mut self, n: usize) -> bool {
        match self.pos.checked_add(n) {
            Some(end) if end <= self.buf.len() => {
                self.pos = end;
                true
            }
            _ => false,
        }
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Option<u16> {
        let b = self.read_bytes(2)?;
        Some(u16::from_ne_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Option<u32> {
        let b = self.read_bytes(4)?;
        Some(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Option<i32> {
        let b = self.read_bytes(4)?;
        Some(i32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
    }
}

fn write_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

fn write_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_ne_bytes());
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_ne_bytes());
}

fn serialize_attachment_desc(out: &mut Vec<u8>, desc: &SerializedAttachmentDesc) {
    let tag = if desc.format == TEXTURE_FORMAT_UNSUPPORTED {
        four_byte_tag(TEXTURE_FORMAT_UNSUPPORTED, 0, 0, 1)
    } else {
        four_byte_tag(desc.format, desc.load_op, desc.store_op, desc.sample_count)
    };
    write_u32(out, tag);
}

fn deserialize_attachment_desc(reader: &mut ByteReader<'_>) -> Option<SerializedAttachmentDesc> {
    let tag = reader.read_u32()?;
    let format = ((tag >> 24) & 0xFF) as u8;
    let load_op = ((tag >> 16) & 0xFF) as u8;
    let store_op = ((tag >> 8) & 0xFF) as u8;
    let sample_count = (tag & 0xFF) as u8;

    if format >= TEXTURE_FORMAT_COUNT {
        return None;
    }
    if load_op >= LOAD_OP_COUNT {
        return None;
    }
    if store_op >= STORE_OP_COUNT {
        return None;
    }
    if !is_valid_sample_count(sample_count as u32) {
        return None;
    }

    Some(SerializedAttachmentDesc {
        format,
        load_op,
        store_op,
        sample_count,
    })
}

fn serialize_render_pass_desc(out: &mut Vec<u8>, rp: &SerializedRenderPassDesc) {
    serialize_attachment_desc(out, &rp.color_attachment);
    serialize_attachment_desc(out, &rp.color_resolve_attachment);
    serialize_attachment_desc(out, &rp.depth_stencil_attachment);
    write_u16(out, rp.write_swizzle_key);
    write_u8(out, rp.sample_count);
}

fn deserialize_render_pass_desc(reader: &mut ByteReader<'_>) -> Option<SerializedRenderPassDesc> {
    let color_attachment = deserialize_attachment_desc(reader)?;
    let color_resolve_attachment = deserialize_attachment_desc(reader)?;
    let depth_stencil_attachment = deserialize_attachment_desc(reader)?;
    let write_swizzle_key = reader.read_u16()?;
    let sample_count = reader.read_u8()?;
    if !is_valid_sample_count(sample_count as u32) {
        return None;
    }
    Some(SerializedRenderPassDesc {
        color_attachment,
        color_resolve_attachment,
        depth_stencil_attachment,
        write_swizzle_key,
        sample_count,
    })
}

fn stream_is_pipeline(reader: &mut ByteReader<'_>) -> bool {
    let Some(magic) = reader.read_bytes(MAGIC.len()) else {
        return false;
    };
    if magic != MAGIC {
        return false;
    }
    let Some(version) = reader.read_u32() else {
        return false;
    };
    version == CURRENT_VERSION
}

/// Exact port of `PipelineDescToData` (`SerializePipelineDesc`).
pub fn serialize_pipeline_desc<L: SnippetLookup>(
    lookup: &L,
    desc: &SerializedPipelineDesc,
) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(64 + desc.paint_key.len() * 4);
    out.extend_from_slice(&MAGIC);
    write_u32(&mut out, CURRENT_VERSION);

    // GraphicsPipelineDesc
    write_u32(&mut out, desc.render_step_id);
    if desc.paint_key.is_empty() {
        write_u32(&mut out, 0);
    } else {
        if !is_serializable(lookup, &desc.paint_key) {
            return None;
        }
        write_u32(&mut out, desc.paint_key.len() as u32);
        for &w in &desc.paint_key {
            out.extend_from_slice(&w.to_ne_bytes());
        }
    }

    // RenderPassDesc
    serialize_render_pass_desc(&mut out, &desc.render_pass);

    // End tag
    write_u32(&mut out, BLOB_END_TAG);
    Some(out)
}

/// Exact port of `DataToPipelineDesc` (`DeserializePipelineDesc`).
pub fn deserialize_pipeline_desc<L: SnippetLookup>(
    lookup: &L,
    data: &[u8],
) -> Option<SerializedPipelineDesc> {
    let mut reader = ByteReader::new(data);
    if !stream_is_pipeline(&mut reader) {
        return None;
    }

    let render_step_id = reader.read_u32()?;
    if render_step_id >= NUM_RENDER_STEPS {
        return None;
    }

    let key_len = reader.read_u32()? as usize;
    let mut paint_key = Vec::new();
    if key_len > 0 {
        let byte_len = key_len.checked_mul(4)?;
        let raw_bytes = reader.read_bytes(byte_len)?;
        paint_key.reserve(key_len);
        for chunk in raw_bytes.chunks_exact(4) {
            paint_key.push(i32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        if !is_serializable(lookup, &paint_key) {
            return None;
        }
    }

    let render_pass = deserialize_render_pass_desc(&mut reader)?;

    let end_tag = reader.read_u32()?;
    if end_tag != BLOB_END_TAG {
        return None;
    }

    Some(SerializedPipelineDesc {
        render_step_id,
        paint_key,
        render_pass,
    })
}

fn block_contains_ext_format<L: SnippetLookup>(
    lookup: &L,
    reader: &mut ByteReader<'_>,
    contains_ext_format: &mut bool,
) -> bool {
    let Some(code_snippet_id) = reader.read_i32() else {
        return false;
    };
    let Some((_, num_children, stores_sampler_data)) = lookup.snippet_info(code_snippet_id) else {
        return false;
    };

    if stores_sampler_data {
        let Some(data_length_encoded) = reader.read_i32() else {
            return false;
        };
        if data_length_encoded >= 0
            || data_length_encoded < encode_data_size(EMBEDDED_DATA_SIZE_LIMIT)
        {
            return false;
        }
        let data_length = encode_data_size(data_length_encoded) as usize;
        let Some(skip_bytes) = data_length.checked_mul(4) else {
            return false;
        };
        if reader.position().checked_add(skip_bytes).map_or(true, |e| e > reader.len()) {
            return false;
        }
        if data_length == 3 {
            *contains_ext_format = true;
        }
        if !reader.skip(skip_bytes) {
            return false;
        }
    }

    for _ in 0..num_children {
        if !block_contains_ext_format(lookup, reader, contains_ext_format) {
            return false;
        }
    }
    true
}

/// Exact port of `DataContainsExternalFormat`.
/// Returns `Some(contains_ext_format)` if the serialized blob is well-formed, or `None` if malformed.
pub fn data_contains_external_format<L: SnippetLookup>(
    lookup: &L,
    data: &[u8],
    initial_contains_ext_format: bool,
) -> Option<bool> {
    let mut reader = ByteReader::new(data);
    let mut contains_ext = initial_contains_ext_format;

    if !stream_is_pipeline(&mut reader) {
        return None;
    }

    let render_step_id = reader.read_u32()?;
    if render_step_id >= NUM_RENDER_STEPS {
        return None;
    }

    let key_size = reader.read_u32()? as usize;
    if key_size > 0 {
        let end_of_key = reader.position().checked_add(key_size.checked_mul(4)?)?;
        if end_of_key > reader.len() {
            return None;
        }
        while reader.position() < end_of_key {
            let root_block_header = reader.read_i32()?;
            if root_block_header >= 0 {
                return None;
            }
            if !block_contains_ext_format(lookup, &mut reader, &mut contains_ext) {
                return None;
            }
        }
        if reader.position() != end_of_key {
            return None;
        }
    }

    let rp = deserialize_render_pass_desc(&mut reader)?;
    if rp.color_attachment.format == TEXTURE_FORMAT_EXTERNAL
        || rp.color_resolve_attachment.format == TEXTURE_FORMAT_EXTERNAL
        || rp.depth_stencil_attachment.format == TEXTURE_FORMAT_EXTERNAL
    {
        contains_ext = true;
    }

    let end_tag = reader.read_u32()?;
    if end_tag != BLOB_END_TAG {
        return None;
    }
    debug_assert!(reader.is_at_end());
    Some(contains_ext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shader_code_dict::ShaderCodeDictionaryState;
    use crate::types::{BuiltInCodeSnippetID, Layout, RootBlockType};

    fn sample_rp(color_format: u8) -> SerializedRenderPassDesc {
        SerializedRenderPassDesc {
            color_attachment: SerializedAttachmentDesc {
                format: color_format,
                load_op: 1,
                store_op: 0,
                sample_count: 1,
            },
            color_resolve_attachment: SerializedAttachmentDesc {
                format: TEXTURE_FORMAT_UNSUPPORTED,
                load_op: 0,
                store_op: 0,
                sample_count: 1,
            },
            depth_stencil_attachment: SerializedAttachmentDesc {
                format: 47, // S8
                load_op: 2,
                store_op: 1,
                sample_count: 1,
            },
            write_swizzle_key: 0x1234,
            sample_count: 1,
        }
    }

    #[test]
    fn roundtrip_and_external_format_detection() {
        let dict = ShaderCodeDictionaryState::new(Layout::Std140, false);
        let desc = SerializedPipelineDesc {
            render_step_id: 6,
            paint_key: vec![
                RootBlockType::SrcColor as i32,
                BuiltInCodeSnippetID::HWImageShader as i32,
                encode_data_size(3),
                0x80,
                0x1234,
                0x5678,
                RootBlockType::FinalBlend as i32,
                BuiltInCodeSnippetID::FixedBlendSrcOver as i32,
            ],
            render_pass: sample_rp(19),
        };
        let bytes = serialize_pipeline_desc(&dict, &desc).unwrap();
        let decoded = deserialize_pipeline_desc(&dict, &bytes).unwrap();
        assert_eq!(decoded, desc);

        // External sampler (dataLength == 3) detected!
        assert_eq!(data_contains_external_format(&dict, &bytes, false), Some(true));

        // Regular key with external RenderPass color format detected!
        let desc_ext_rp = SerializedPipelineDesc {
            render_step_id: 6,
            paint_key: vec![
                RootBlockType::SrcColor as i32,
                BuiltInCodeSnippetID::SolidColorShader as i32,
                RootBlockType::FinalBlend as i32,
                BuiltInCodeSnippetID::FixedBlendSrcOver as i32,
            ],
            render_pass: sample_rp(TEXTURE_FORMAT_EXTERNAL),
        };
        let bytes2 = serialize_pipeline_desc(&dict, &desc_ext_rp).unwrap();
        assert_eq!(data_contains_external_format(&dict, &bytes2, false), Some(true));

        // Regular key + regular RenderPass -> false
        let desc_reg = SerializedPipelineDesc {
            render_step_id: 6,
            paint_key: desc_ext_rp.paint_key.clone(),
            render_pass: sample_rp(19),
        };
        let bytes3 = serialize_pipeline_desc(&dict, &desc_reg).unwrap();
        assert_eq!(data_contains_external_format(&dict, &bytes3, false), Some(false));

        // Corrupt magic rejected
        let mut corrupt = bytes3.clone();
        corrupt[0] ^= 0xFF;
        assert!(deserialize_pipeline_desc(&dict, &corrupt).is_none());
        assert!(data_contains_external_format(&dict, &corrupt, false).is_none());
    }
}
