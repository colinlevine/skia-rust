//! OpenType / SFNT utility routines: table checksums, font renaming, and OS/2 fsType flags.
//!
//! Direct safe Rust port of `src/sfnt/SkOTUtils.cpp`.

use crate::name_table::{
    encoding_id, name_id, platform_id, FORMAT_0, NAME_RECORD_SIZE, NAME_TABLE_HEADER_SIZE,
    NAME_TABLE_TAG,
};

/// Size of `SkSFNTHeader` in bytes.
pub const SFNT_HEADER_SIZE: usize = 12;
/// Size of `SkSFNTHeader::TableDirectoryEntry` in bytes.
pub const TABLE_DIRECTORY_ENTRY_SIZE: usize = 16;
/// Size of `SkOTTableHead` in bytes.
pub const HEAD_TABLE_SIZE: usize = 54;
/// Byte offset of `checksumAdjustment` inside `SkOTTableHead`.
pub const HEAD_CHECKSUM_ADJUSTMENT_OFFSET: usize = 8;
/// Required OpenType whole-font checksum constant (`0xB1B0AFBA`).
pub const HEAD_FONT_CHECKSUM: u32 = 0xB1B0_AFBA;
/// `'head'` table tag.
pub const HEAD_TABLE_TAG: [u8; 4] = *b"head";

/// `SkAdvancedTypefaceMetrics::kNotEmbeddable_FontFlag` (`1 << 1`).
pub const FONT_FLAG_NOT_EMBEDDABLE: u8 = 1 << 1;
/// `SkAdvancedTypefaceMetrics::kNotSubsettable_FontFlag` (`1 << 2`).
pub const FONT_FLAG_NOT_SUBSETTABLE: u8 = 1 << 2;

/// OS/2 `fsType` host-endian bit masks.
pub const FS_TYPE_RESTRICTED_BIT: u16 = 1 << 1;
pub const FS_TYPE_NO_SUBSETTING_BIT: u16 = 1 << 8;
pub const FS_TYPE_BITMAP_BIT: u16 = 1 << 9;

/// Round a logical SFNT table size up to a 4-byte multiple.
#[inline]
pub fn calc_table_size(logical_length: usize) -> Option<usize> {
    logical_length.checked_add(3).map(|n| n & !3)
}

/// Calculate the OpenType big-endian 32-bit table checksum.
///
/// Mirrors `SkOTUtils::CalcTableChecksum`. If `data.len()` is not a multiple of 4,
/// the trailing 1..3 bytes are zero-padded on the right.
pub fn calc_table_checksum(data: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let word = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        sum = sum.wrapping_add(word);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut padded = [0u8; 4];
        padded[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(padded));
    }
    sum
}

/// Stream abstraction used by [`rename_font`] so both in-memory slices and C++ `SkStreamAsset`
/// callbacks follow the exact read/rewind/skip protocol.
pub trait RenameFontStream {
    fn read(&mut self, buf: &mut [u8]) -> usize;
    fn skip(&mut self, len: usize) -> usize;
    fn rewind(&mut self) -> bool;
    fn get_length(&self) -> usize;
}

/// Simple slice-backed [`RenameFontStream`].
pub struct SliceFontStream<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> SliceFontStream<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
}

impl RenameFontStream for SliceFontStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        let avail = self.data.len().saturating_sub(self.pos);
        let n = buf.len().min(avail);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        n
    }

    fn skip(&mut self, len: usize) -> usize {
        let avail = self.data.len().saturating_sub(self.pos);
        let n = len.min(avail);
        self.pos += n;
        n
    }

    fn rewind(&mut self) -> bool {
        self.pos = 0;
        true
    }

    fn get_length(&self) -> usize {
        self.data.len()
    }
}

/// Required `'name'` record types written by `SkOTUtils::RenameFont`.
const RENAME_NAME_IDS: [u16; 5] = [
    name_id::FONT_FAMILY_NAME,
    name_id::FONT_SUBFAMILY_NAME,
    name_id::UNIQUE_FONT_IDENTIFIER,
    name_id::FULL_FONT_NAME,
    name_id::POSTSCRIPT_NAME,
];

/// Required Windows encodings written by `SkOTUtils::RenameFont`.
const RENAME_WINDOWS_ENCODINGS: [u16; 2] = [
    encoding_id::windows::SYMBOL,
    encoding_id::windows::UNICODE_BMP_UCS2,
];

const WINDOWS_LCID_EN_US: u16 = 0x0409;

/// Rename an SFNT font by replacing its `'name'` table and updating directory offsets and checksums.
///
/// Mirrors `SkOTUtils::RenameFont` in `src/sfnt/SkOTUtils.cpp` bit-for-bit.
pub fn rename_font<S: RenameFontStream>(stream: &mut S, font_name: &[u8]) -> Option<Vec<u8>> {
    // Read the SFNT header (12 bytes).
    let mut header = [0u8; SFNT_HEADER_SIZE];
    if stream.read(&mut header) < SFNT_HEADER_SIZE {
        return None;
    }

    // Find the existing 'name' table in the directory.
    let num_tables = u16::from_be_bytes([header[4], header[5]]) as usize;
    let mut table_entry = [0u8; TABLE_DIRECTORY_ENTRY_SIZE];
    let mut found_index = None;
    for table_index in 0..num_tables {
        if stream.read(&mut table_entry) < TABLE_DIRECTORY_ENTRY_SIZE {
            return None;
        }
        if table_entry[0..4] == NAME_TABLE_TAG {
            found_index = Some(table_index);
            break;
        }
    }
    let table_index = found_index?;

    if !stream.rewind() {
        return None;
    }

    // Each name record stores its UTF-16 byte length in a 16-bit field.
    let font_name_len = font_name.len();
    if font_name_len > (u16::MAX as usize) / 2 {
        return None;
    }

    let record_count = RENAME_WINDOWS_ENCODINGS.len() * RENAME_NAME_IDS.len();
    let name_table_logical_size =
        NAME_TABLE_HEADER_SIZE + (record_count * NAME_RECORD_SIZE) + (font_name_len * 2);
    let name_table_physical_size = (name_table_logical_size + 3) & !3;

    let old_name_logical_length = u32::from_be_bytes([
        table_entry[12],
        table_entry[13],
        table_entry[14],
        table_entry[15],
    ]);
    if old_name_logical_length > u32::MAX - 3 {
        return None;
    }
    let old_name_physical_size = ((old_name_logical_length + 3) & !3) as usize;
    let old_name_offset = u32::from_be_bytes([
        table_entry[8],
        table_entry[9],
        table_entry[10],
        table_entry[11],
    ]) as usize;

    let font_data_length = stream.get_length();
    let header_and_dir_size = SFNT_HEADER_SIZE + num_tables * TABLE_DIRECTORY_ENTRY_SIZE;
    if old_name_offset < header_and_dir_size
        || old_name_offset > font_data_length
        || old_name_physical_size > font_data_length - old_name_offset
    {
        return None;
    }

    let original_data_size = font_data_length - old_name_physical_size;
    if original_data_size > (u32::MAX as usize) - 3 {
        return None;
    }
    let padded_original_data_size = (original_data_size + 3) & !3;
    if padded_original_data_size > (u32::MAX as usize) - name_table_physical_size {
        return None;
    }
    let new_data_size = padded_original_data_size + name_table_physical_size;

    let mut data = vec![0u8; new_data_size];

    if stream.read(&mut data[..old_name_offset]) < old_name_offset {
        return None;
    }
    if stream.skip(old_name_physical_size) < old_name_physical_size {
        return None;
    }
    let suffix_len = original_data_size - old_name_offset;
    if stream.read(&mut data[old_name_offset..original_data_size]) < suffix_len {
        return None;
    }
    // Bytes in original_data_size..padded_original_data_size are already zero.

    // Fix up directory entry offsets after the removed 'name' table and locate 'head'.
    let mut head_entry_pos: Option<usize> = None;
    for i in 0..num_tables {
        let entry_pos = SFNT_HEADER_SIZE + i * TABLE_DIRECTORY_ENTRY_SIZE;
        let old_offset = u32::from_be_bytes([
            data[entry_pos + 8],
            data[entry_pos + 9],
            data[entry_pos + 10],
            data[entry_pos + 11],
        ]) as usize;
        if old_offset > old_name_offset {
            if old_offset < old_name_offset + old_name_physical_size {
                return None;
            }
            let fixed_offset = (old_offset - old_name_physical_size) as u32;
            data[entry_pos + 8..entry_pos + 12].copy_from_slice(&fixed_offset.to_be_bytes());
        }
        if data[entry_pos..entry_pos + 4] == HEAD_TABLE_TAG {
            head_entry_pos = Some(entry_pos);
        }
    }

    // Point the 'name' directory entry to the appended 'name' table.
    let name_entry_pos = SFNT_HEADER_SIZE + table_index * TABLE_DIRECTORY_ENTRY_SIZE;
    data[name_entry_pos + 12..name_entry_pos + 16]
        .copy_from_slice(&(name_table_logical_size as u32).to_be_bytes());
    data[name_entry_pos + 8..name_entry_pos + 12]
        .copy_from_slice(&(padded_original_data_size as u32).to_be_bytes());

    // Write the new 'name' table header.
    let nt = padded_original_data_size;
    let string_offset = (NAME_TABLE_HEADER_SIZE + record_count * NAME_RECORD_SIZE) as u16;
    data[nt..nt + 2].copy_from_slice(&FORMAT_0.to_be_bytes());
    data[nt + 2..nt + 4].copy_from_slice(&(record_count as u16).to_be_bytes());
    data[nt + 4..nt + 6].copy_from_slice(&string_offset.to_be_bytes());

    // Write the 10 'name' records (2 Windows encodings x 5 predefined NameIDs).
    let name_utf16_len = (font_name_len * 2) as u16;
    let mut rec_pos = nt + NAME_TABLE_HEADER_SIZE;
    for &encoding in &RENAME_WINDOWS_ENCODINGS {
        for &nid in &RENAME_NAME_IDS {
            data[rec_pos..rec_pos + 2].copy_from_slice(&platform_id::WINDOWS.to_be_bytes());
            data[rec_pos + 2..rec_pos + 4].copy_from_slice(&encoding.to_be_bytes());
            data[rec_pos + 4..rec_pos + 6].copy_from_slice(&WINDOWS_LCID_EN_US.to_be_bytes());
            data[rec_pos + 6..rec_pos + 8].copy_from_slice(&nid.to_be_bytes());
            data[rec_pos + 8..rec_pos + 10].copy_from_slice(&name_utf16_len.to_be_bytes());
            data[rec_pos + 10..rec_pos + 12].copy_from_slice(&0u16.to_be_bytes());
            rec_pos += NAME_RECORD_SIZE;
        }
    }

    // Write the UTF-16BE string storage (matching C++ `SkEndian_SwapBE16(fontName[i])` for signed char).
    let mut str_pos = nt + (string_offset as usize);
    for &ch in font_name {
        let code_unit = (ch as i8) as i16 as u16;
        data[str_pos..str_pos + 2].copy_from_slice(&code_unit.to_be_bytes());
        str_pos += 2;
    }
    // Trailing padding bytes nt + name_table_logical_size .. nt + name_table_physical_size are already 0.

    // Update the 'name' table checksum in the directory entry.
    let name_checksum = calc_table_checksum(&data[nt..nt + name_table_physical_size]);
    data[name_entry_pos + 4..name_entry_pos + 8].copy_from_slice(&name_checksum.to_be_bytes());

    // Update the whole-font checksumAdjustment in the 'head' table if present and in bounds.
    if let Some(head_pos) = head_entry_pos {
        let head_offset = u32::from_be_bytes([
            data[head_pos + 8],
            data[head_pos + 9],
            data[head_pos + 10],
            data[head_pos + 11],
        ]) as usize;
        if head_offset >= header_and_dir_size
            && original_data_size >= HEAD_TABLE_SIZE
            && head_offset <= original_data_size - HEAD_TABLE_SIZE
        {
            let adj_pos = head_offset + HEAD_CHECKSUM_ADJUSTMENT_OFFSET;
            data[adj_pos..adj_pos + 4].copy_from_slice(&0u32.to_be_bytes());
            let unadjusted = calc_table_checksum(&data);
            let adjustment = HEAD_FONT_CHECKSUM.wrapping_sub(unadjusted);
            data[adj_pos..adj_pos + 4].copy_from_slice(&adjustment.to_be_bytes());
        }
    }

    Some(data)
}

/// Compute `SkAdvancedTypefaceMetrics::FontFlags` bits from a big-endian OS/2 `fsType` field.
///
/// Mirrors `SkOTUtils::SetAdvancedTypefaceFlags` in `src/sfnt/SkOTUtils.cpp`.
#[inline]
pub fn advanced_typeface_flags_from_fs_type(fs_type_raw_be: u16) -> u8 {
    let fs_type = u16::from_be(fs_type_raw_be);
    let mut flags: u8 = 0;
    if fs_type != 0 {
        if (fs_type & (FS_TYPE_RESTRICTED_BIT | FS_TYPE_BITMAP_BIT)) != 0 {
            flags |= FONT_FLAG_NOT_EMBEDDABLE;
        }
        if (fs_type & FS_TYPE_NO_SUBSETTING_BIT) != 0 {
            flags |= FONT_FLAG_NOT_SUBSETTABLE;
        }
    }
    flags
}
