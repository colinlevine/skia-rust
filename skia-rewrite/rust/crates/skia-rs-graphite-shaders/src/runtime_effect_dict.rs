//! Safe Rust port of `src/gpu/graphite/RuntimeEffectDictionary.cpp`.
//!
//! Tracks live `SkRuntimeEffect` and `SkMeshSpecification` registrations keyed by their
//! assigned code-snippet ID, verifying hash consistency on duplicate insertion.

use std::collections::HashMap;

/// Pure-Rust state tracking snippet-ID -> effect/mesh-spec hash mappings for one `Recording`.
#[derive(Clone, Debug, Default)]
pub struct RuntimeEffectDictState {
    effect_hashes: HashMap<i32, u32>,
    mesh_spec_hashes: HashMap<i32, u32>,
}

impl RuntimeEffectDictState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `(code_snippet_id -> effect_hash)`.
    /// Returns `true` if consistent (either newly inserted or matching previous hash),
    /// or `false` if a conflicting hash was already registered for `code_snippet_id`.
    pub fn set_effect(&mut self, code_snippet_id: i32, effect_hash: u32) -> bool {
        if let Some(&existing) = self.effect_hashes.get(&code_snippet_id) {
            if existing != effect_hash {
                return false;
            }
        }
        self.effect_hashes.insert(code_snippet_id, effect_hash);
        true
    }

    /// Records `(code_snippet_id -> mesh_spec_hash)`.
    /// Returns `true` if consistent, `false` on conflicting hash.
    pub fn set_mesh_spec(&mut self, code_snippet_id: i32, spec_hash: u32) -> bool {
        if let Some(&existing) = self.mesh_spec_hashes.get(&code_snippet_id) {
            if existing != spec_hash {
                return false;
            }
        }
        self.mesh_spec_hashes.insert(code_snippet_id, spec_hash);
        true
    }

    pub fn find_effect_hash(&self, code_snippet_id: i32) -> Option<u32> {
        self.effect_hashes.get(&code_snippet_id).copied()
    }

    pub fn find_mesh_spec_hash(&self, code_snippet_id: i32) -> Option<u32> {
        self.mesh_spec_hashes.get(&code_snippet_id).copied()
    }

    pub fn reset(&mut self) {
        self.effect_hashes.clear();
        self.mesh_spec_hashes.clear();
    }

    pub fn effect_count(&self) -> usize {
        self.effect_hashes.len()
    }

    pub fn mesh_spec_count(&self) -> usize {
        self.mesh_spec_hashes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_effect_dict_consistency_and_reset() {
        let mut dict = RuntimeEffectDictState::new();
        assert!(dict.set_effect(1100, 0xDEAD_BEEF));
        assert!(dict.set_effect(1100, 0xDEAD_BEEF));
        assert!(!dict.set_effect(1100, 0x1234_5678));
        assert_eq!(dict.find_effect_hash(1100), Some(0xDEAD_BEEF));
        assert_eq!(dict.find_effect_hash(1101), None);

        assert!(dict.set_mesh_spec(1101, 0xCAFE_BABE));
        assert!(dict.set_mesh_spec(1101, 0xCAFE_BABE));
        assert!(!dict.set_mesh_spec(1101, 0x0000_0001));
        assert_eq!(dict.find_mesh_spec_hash(1101), Some(0xCAFE_BABE));

        assert_eq!(dict.effect_count(), 1);
        assert_eq!(dict.mesh_spec_count(), 1);
        dict.reset();
        assert_eq!(dict.effect_count(), 0);
        assert_eq!(dict.mesh_spec_count(), 0);
    }
}
