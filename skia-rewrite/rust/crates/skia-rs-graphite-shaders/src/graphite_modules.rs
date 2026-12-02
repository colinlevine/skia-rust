//! Safe Rust port of `src/sksl/SkSLGraphiteModules.cpp`.
//!
//! Registers the minified Graphite SkSL fragment and vertex modules exactly once with
//! `skia-rs-sksl-core`'s module store (`SkSL::Loader::SetGraphiteModuleData`).

use std::sync::OnceLock;

use skia_rs_sksl_core::module::{get_graphite_module_data, set_graphite_module_data, ModuleType};

static LOADED: OnceLock<()> = OnceLock::new();

/// Loads Graphite's fragment and vertex SkSL modules into `skia-rs-sksl-core` once.
///
/// Mirrors `SkSL::Loader::LoadGraphiteModules()` (`SkOnce` guard invoking
/// `SetGraphiteModuleData`). Safe to call concurrently from multiple threads.
/// Returns `true` if this call performed initialization, `false` if already initialized.
pub fn load_graphite_modules(frag: &str, vert: &str) -> bool {
    let mut did_init = false;
    LOADED.get_or_init(|| {
        // Ignore Err if another code path already registered module data directly.
        let _ = set_graphite_module_data(frag, vert);
        did_init = true;
    });
    did_init
}

/// Returns whether Graphite modules have been loaded via [`load_graphite_modules`].
pub fn are_graphite_modules_loaded() -> bool {
    LOADED.get().is_some()
}

/// Retrieves the currently registered Graphite fragment or vertex module text.
pub fn get_loaded_graphite_module(module_type: ModuleType) -> Option<String> {
    get_graphite_module_data(module_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_graphite_modules_idempotent() {
        let first = load_graphite_modules("half4 sk_error() { return half4(1,0,1,1); }", "void vs() {}");
        let second = load_graphite_modules("other_frag", "other_vert");
        assert!(are_graphite_modules_loaded());
        assert!(!second);
        // Either this test initialized it or another test did, but data is present and non-empty.
        let frag = get_loaded_graphite_module(ModuleType::SkslGraphiteFrag).unwrap();
        let vert = get_loaded_graphite_module(ModuleType::SkslGraphiteVert).unwrap();
        assert!(!frag.is_empty());
        assert!(!vert.is_empty());
        if first {
            assert!(frag.contains("sk_error"));
            assert!(vert.contains("vs"));
        }
    }
}
