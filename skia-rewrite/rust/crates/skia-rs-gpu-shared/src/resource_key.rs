//! Safe Rust port of `src/gpu/ResourceKey.cpp` and `src/gpu/ResourceKey.h`.

use skia_rs_math::checksum::hash32;
use std::sync::atomic::{AtomicI32, Ordering};

pub const INVALID_DOMAIN: u16 = 0;

static NEXT_RESOURCE_TYPE: AtomicI32 = AtomicI32::new((INVALID_DOMAIN as i32) + 1);
static NEXT_UNIQUE_DOMAIN: AtomicI32 = AtomicI32::new((INVALID_DOMAIN as i32) + 1);

/// Exact port of `skgpu::ScratchKey::GenerateResourceType()`.
/// Returns `None` if the `u16::MAX` limit is exceeded.
pub fn generate_resource_type() -> Option<u16> {
    let t = NEXT_RESOURCE_TYPE.fetch_add(1, Ordering::Relaxed);
    if t > (u16::MAX as i32) {
        None
    } else {
        Some(t as u16)
    }
}

/// Exact port of `skgpu::UniqueKey::GenerateDomain()`.
/// Returns `None` if the `u16::MAX` limit is exceeded.
pub fn generate_domain() -> Option<u16> {
    let d = NEXT_UNIQUE_DOMAIN.fetch_add(1, Ordering::Relaxed);
    if d > (u16::MAX as i32) {
        None
    } else {
        Some(d as u16)
    }
}

/// Exact port of `skgpu::ResourceKeyHash(const uint32_t* data, size_t size)` operating on raw bytes.
#[inline]
pub fn resource_key_hash_bytes(bytes: &[u8]) -> u32 {
    hash32(bytes, 0)
}

/// Exact port of `skgpu::ResourceKeyHash` operating on a `u32` slice.
pub fn resource_key_hash_u32s(words: &[u32]) -> u32 {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for &w in words {
        bytes.extend_from_slice(&w.to_ne_bytes());
    }
    hash32(&bytes, 0)
}

/// Safe Rust representation of `skgpu::ResourceKey` (base of `ScratchKey` and `UniqueKey`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceKey {
    /// `[hash, domain | (data32_count << 16), data...]`
    words: Vec<u32>,
}

impl Default for ResourceKey {
    fn default() -> Self {
        Self::invalid()
    }
}

impl ResourceKey {
    pub const HASH_IDX: usize = 0;
    pub const DOMAIN_AND_SIZE_IDX: usize = 1;
    pub const META_DATA_CNT: usize = 2;

    pub fn invalid() -> Self {
        Self {
            words: vec![0, INVALID_DOMAIN as u32],
        }
    }

    pub fn reset(&mut self) {
        self.words.clear();
        self.words.push(0);
        self.words.push(INVALID_DOMAIN as u32);
    }

    pub fn from_domain_and_data(domain: u16, data: &[u32]) -> Self {
        debug_assert!(domain != INVALID_DOMAIN);
        debug_assert!(data.len() <= u16::MAX as usize);
        let mut words = Vec::with_capacity(Self::META_DATA_CNT + data.len());
        words.push(0);
        words.push((domain as u32) | ((data.len() as u32) << 16));
        words.extend_from_slice(data);
        let h = resource_key_hash_u32s(&words[1..]);
        words[Self::HASH_IDX] = h;
        Self { words }
    }

    #[inline]
    pub fn domain(&self) -> u16 {
        (self.words[Self::DOMAIN_AND_SIZE_IDX] & 0xffff) as u16
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        self.domain() != INVALID_DOMAIN
    }

    #[inline]
    pub fn hash(&self) -> u32 {
        debug_assert!(self.is_valid());
        self.words[Self::HASH_IDX]
    }

    #[inline]
    pub fn data(&self) -> &[u32] {
        debug_assert!(self.is_valid());
        &self.words[Self::META_DATA_CNT..]
    }

    #[inline]
    pub fn data_size(&self) -> usize {
        ((self.words[Self::DOMAIN_AND_SIZE_IDX] >> 16) as usize) * 4
    }

    #[inline]
    pub fn size(&self) -> usize {
        self.data_size() + Self::META_DATA_CNT * 4
    }
}

/// Safe Rust `FixedSizeKey<N>` matching `skgpu::FixedSizeKey<SizeInUInt32>`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FixedSizeKey<const N: usize> {
    hash: u32,
    packed_data: [u32; N],
}

impl<const N: usize> FixedSizeKey<N> {
    pub fn new(packed_data: [u32; N]) -> Self {
        let hash = resource_key_hash_u32s(&packed_data);
        Self { hash, packed_data }
    }

    #[inline]
    pub const fn hash(&self) -> u32 {
        self.hash
    }

    #[inline]
    pub const fn data(&self) -> &[u32; N] {
        &self.packed_data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_generators_and_keys() {
        let t1 = generate_resource_type().unwrap();
        let t2 = generate_resource_type().unwrap();
        assert!(t1 >= 1 && t2 > t1);

        let d1 = generate_domain().unwrap();
        let d2 = generate_domain().unwrap();
        assert!(d1 >= 1 && d2 > d1);

        let k1 = ResourceKey::from_domain_and_data(d1, &[10, 20, 30]);
        let k2 = ResourceKey::from_domain_and_data(d1, &[10, 20, 30]);
        let k3 = ResourceKey::from_domain_and_data(d2, &[10, 20, 30]);
        assert!(k1.is_valid());
        assert_eq!(k1, k2);
        assert_eq!(k1.hash(), k2.hash());
        assert_ne!(k1, k3);
        assert_eq!(k1.data_size(), 12);
        assert_eq!(k1.size(), 20);

        let fk = FixedSizeKey::new([1u32, 2, 3, 4]);
        assert_eq!(fk.hash(), resource_key_hash_u32s(&[1, 2, 3, 4]));
    }
}
