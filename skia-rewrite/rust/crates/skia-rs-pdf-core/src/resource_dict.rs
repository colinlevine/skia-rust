//! Safe Rust port of `src/pdf/SkPDFResourceDict.cpp`.

use std::fmt::Write as _;

use crate::types::{self, ByteSink};

/// Resource categories matching `SkPDFResourceType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ResourceType {
    ExtGState = 0,
    Pattern = 1,
    XObject = 2,
    Font = 3,
}

impl ResourceType {
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::ExtGState),
            1 => Some(Self::Pattern),
            2 => Some(Self::XObject),
            3 => Some(Self::Font),
            _ => None,
        }
    }

    pub const fn prefix(self) -> char {
        match self {
            Self::ExtGState => 'G',
            Self::Pattern => 'P',
            Self::XObject => 'X',
            Self::Font => 'F',
        }
    }

    pub const fn dict_key(self) -> &'static str {
        match self {
            Self::ExtGState => "ExtGState",
            Self::Pattern => "Pattern",
            Self::XObject => "XObject",
            Self::Font => "Font",
        }
    }
}

/// Standard PDF ProcSet names emitted by `SkPDFMakeResourceDict`.
pub const PROC_SETS: [&str; 5] = ["PDF", "Text", "ImageB", "ImageC", "ImageI"];

/// Formats a resource name without leading slash (e.g. `"G12"`, `"F3"`).
pub fn format_resource_name(ty: ResourceType, key: i32) -> String {
    let mut s = String::with_capacity(12);
    s.push(ty.prefix());
    let _ = write!(&mut s, "{}", key);
    s
}

/// Appends a PDF resource name with leading slash (e.g. `"/G12"`, `"/P7"`) into any `ByteSink`.
#[inline]
pub fn write_resource_name_into<S: ByteSink + ?Sized>(out: &mut S, ty: ResourceType, key: i32) {
    out.push_byte(b'/');
    out.push_byte(ty.prefix() as u8);
    types::write_int_into(out, key);
}

/// Appends a PDF resource name with leading slash (e.g. `"/G12"`, `"/P7"`).
#[inline]
pub fn write_resource_name(out: &mut Vec<u8>, ty: ResourceType, key: i32) {
    write_resource_name_into(out, ty, key);
}

/// One sub-dictionary of a PDF resource dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceSubdict {
    pub dict_key: &'static str,
    pub entries: Vec<(String, i32)>,
}

/// Builds the non-empty subdictionaries for a PDF resource dictionary in the
/// exact canonical Skia order: `ExtGState`, `Pattern`, `XObject`, `Font`.
pub fn build_resource_subdicts(
    graphic_states: &[i32],
    shaders: &[i32],
    xobjects: &[i32],
    fonts: &[i32],
) -> Vec<ResourceSubdict> {
    let mut result = Vec::with_capacity(4);
    let lists = [
        (ResourceType::ExtGState, graphic_states),
        (ResourceType::Pattern, shaders),
        (ResourceType::XObject, xobjects),
        (ResourceType::Font, fonts),
    ];
    for (ty, list) in lists {
        if !list.is_empty() {
            let entries = list
                .iter()
                .map(|&r| (format_resource_name(ty, r), r))
                .collect();
            result.push(ResourceSubdict {
                dict_key: ty.dict_key(),
                entries,
            });
        }
    }
    result
}

/// Serializes a complete PDF resource dictionary directly to bytes, matching
/// `SkPDFMakeResourceDict` byte-for-byte without intermediate `PdfDict`/`String` allocations.
pub fn make_resource_dict_bytes(
    graphic_states: &[i32],
    shaders: &[i32],
    xobjects: &[i32],
    fonts: &[i32],
) -> Vec<u8> {
    let total_entries = graphic_states.len() + shaders.len() + xobjects.len() + fonts.len();
    let mut out = Vec::with_capacity(64 + total_entries * 16);
    out.extend_from_slice(b"<</ProcSet [/PDF /Text /ImageB /ImageC /ImageI]");
    let lists = [
        (ResourceType::ExtGState, graphic_states),
        (ResourceType::Pattern, shaders),
        (ResourceType::XObject, xobjects),
        (ResourceType::Font, fonts),
    ];
    for (ty, list) in lists {
        if !list.is_empty() {
            out.push(b'\n');
            out.push(b'/');
            out.extend_from_slice(ty.dict_key().as_bytes());
            out.extend_from_slice(b" <<");
            for (i, &r) in list.iter().enumerate() {
                if i > 0 {
                    out.push(b'\n');
                }
                write_resource_name(&mut out, ty, r);
                out.push(b' ');
                types::write_indirect_ref(&mut out, r);
            }
            out.extend_from_slice(b">>");
        }
    }
    out.extend_from_slice(b">>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_resource_name() {
        let mut out = Vec::new();
        write_resource_name(&mut out, ResourceType::ExtGState, 5);
        assert_eq!(out, b"/G5");

        out.clear();
        write_resource_name(&mut out, ResourceType::Pattern, 12);
        assert_eq!(out, b"/P12");

        out.clear();
        write_resource_name(&mut out, ResourceType::XObject, 0);
        assert_eq!(out, b"/X0");

        out.clear();
        write_resource_name(&mut out, ResourceType::Font, 99);
        assert_eq!(out, b"/F99");
    }

    #[test]
    fn test_build_resource_subdicts() {
        let subdicts = build_resource_subdicts(&[3, 4], &[], &[10], &[7]);
        assert_eq!(subdicts.len(), 3);
        assert_eq!(subdicts[0].dict_key, "ExtGState");
        assert_eq!(subdicts[0].entries, vec![("G3".into(), 3), ("G4".into(), 4)]);
        assert_eq!(subdicts[1].dict_key, "XObject");
        assert_eq!(subdicts[1].entries, vec![("X10".into(), 10)]);
        assert_eq!(subdicts[2].dict_key, "Font");
        assert_eq!(subdicts[2].entries, vec![("F7".into(), 7)]);
    }

    #[test]
    fn test_make_resource_dict_bytes_matches_pdf_dict() {
        use crate::pdf_obj::{PdfArray, PdfDict, PdfVal};
        let cases: &[(&[i32], &[i32], &[i32], &[i32])] = &[
            (&[], &[], &[], &[]),
            (&[3, 4], &[], &[10], &[7]),
            (&[1], &[2, 99], &[5, 6, 7], &[12]),
        ];
        for &(gs, sh, xo, fn_) in cases {
            let mut dict = PdfDict::new();
            let mut proc_sets = PdfArray::with_capacity(PROC_SETS.len());
            for proc_name in PROC_SETS {
                proc_sets.push_name_escaped(proc_name.as_bytes());
            }
            dict.insert_array("ProcSet", proc_sets);
            for sub in build_resource_subdicts(gs, sh, xo, fn_) {
                let mut sub_dict = PdfDict::with_capacity(sub.entries.len());
                for (name, ref_num) in sub.entries {
                    sub_dict.insert_escaped_key(name.as_bytes(), PdfVal::Ref(ref_num));
                }
                dict.insert_dict(sub.dict_key, sub_dict);
            }
            assert_eq!(make_resource_dict_bytes(gs, sh, xo, fn_), dict.to_bytes());
        }
    }
}
