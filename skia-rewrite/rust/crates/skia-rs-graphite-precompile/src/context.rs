//! Safe Rust port of `src/gpu/graphite/PrecompileContext.cpp`.

/// Mirror of `skgpu::graphite::PrecompileContext::StatOptions`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StatOptions {
    Precompile = 0,
    PipelineCache = 1,
}

impl StatOptions {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Precompile),
            1 => Some(Self::PipelineCache),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::PrecompileContext::ExternalFormatResult`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExternalFormatResult {
    Invalid = 0,
    NoExternalFormat = 1,
    HasExternalFormat = 2,
}

impl ExternalFormatResult {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Invalid),
            1 => Some(Self::NoExternalFormat),
            2 => Some(Self::HasExternalFormat),
            _ => None,
        }
    }
}

/// Action to take for `PrecompileContext::reportPipelineStats`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StatsReportAction {
    ReportPrecompileStats = 0,
    ReportCacheStats = 1,
}

/// Decide which cache stats report method to invoke for `StatOptions`.
#[inline]
pub const fn decide_stats_report_action(option: StatOptions) -> StatsReportAction {
    match option {
        StatOptions::Precompile => StatsReportAction::ReportPrecompileStats,
        StatOptions::PipelineCache => StatsReportAction::ReportCacheStats,
    }
}

/// Compute the purge cutoff timestamp in nanoseconds given `now_ns` and `ms_not_used`.
///
/// Mirrors `skgpu::StdSteadyClock::now() - msNotUsed`.
#[inline]
pub const fn compute_purge_cutoff_ns(now_ns: i64, ms_not_used: i64) -> i64 {
    let delta_ns = ms_not_used.saturating_mul(1_000_000);
    now_ns.saturating_sub(delta_ns)
}

/// Convert the `(deserialized_ok, contains_external_format)` pair from
/// `DataContainsExternalFormat` into `ExternalFormatResult`.
#[inline]
pub const fn classify_external_format(
    deserialized_ok: bool,
    contains_external_format: bool,
) -> ExternalFormatResult {
    if !deserialized_ok {
        ExternalFormatResult::Invalid
    } else if contains_external_format {
        ExternalFormatResult::HasExternalFormat
    } else {
        ExternalFormatResult::NoExternalFormat
    }
}

/// Trait abstracting the host callbacks required to execute `PrecompileContext`
/// operations without touching raw C++ objects in safe Rust.
pub trait PrecompileContextHost {
    fn deserialize_pipeline_key(&mut self) -> bool;
    fn create_precompile_handle(&mut self);
    fn has_render_step(&self) -> bool;
    fn compute_unique_hash(&self) -> u32;
    fn format_pipeline_label(&mut self);
    fn check_external_format(&mut self) -> Option<bool>;
}

/// Orchestrate `PrecompileContext::precompile(serializedPipelineKey)`.
pub fn execute_precompile<H: PrecompileContextHost>(host: &mut H, precompile_enabled: bool) -> bool {
    if !precompile_enabled {
        return false;
    }
    if !host.deserialize_pipeline_key() {
        return false;
    }
    host.create_precompile_handle();
    true
}

/// Orchestrate `PrecompileContext::getPipelineLabel(serializedPipelineKey, uniqueHash)`.
///
/// Returns `(ok, unique_hash)` where `unique_hash` is `0` on failure or when not requested.
pub fn execute_get_pipeline_label<H: PrecompileContextHost>(
    host: &mut H,
    precompile_enabled: bool,
    want_unique_hash: bool,
) -> (bool, u32) {
    if !precompile_enabled {
        return (false, 0);
    }
    if !host.deserialize_pipeline_key() {
        return (false, 0);
    }
    if !host.has_render_step() {
        return (false, 0);
    }
    let hash = if want_unique_hash {
        host.compute_unique_hash()
    } else {
        0
    };
    host.format_pipeline_label();
    (true, hash)
}

/// Orchestrate `PrecompileContext::containsExternalFormat(serializedPipelineKey)`.
pub fn execute_contains_external_format<H: PrecompileContextHost>(
    host: &mut H,
    precompile_enabled: bool,
) -> ExternalFormatResult {
    if !precompile_enabled {
        return ExternalFormatResult::Invalid;
    }
    match host.check_external_format() {
        Some(has_ext) => classify_external_format(true, has_ext),
        None => ExternalFormatResult::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        deserialize_ok: bool,
        has_step: bool,
        hash: u32,
        ext_result: Option<bool>,
        created_handle: bool,
        formatted_label: bool,
    }

    impl PrecompileContextHost for MockHost {
        fn deserialize_pipeline_key(&mut self) -> bool {
            self.deserialize_ok
        }
        fn create_precompile_handle(&mut self) {
            self.created_handle = true;
        }
        fn has_render_step(&self) -> bool {
            self.has_step
        }
        fn compute_unique_hash(&self) -> u32 {
            self.hash
        }
        fn format_pipeline_label(&mut self) {
            self.formatted_label = true;
        }
        fn check_external_format(&mut self) -> Option<bool> {
            self.ext_result
        }
    }

    #[test]
    fn stats_and_purge_math() {
        assert_eq!(
            decide_stats_report_action(StatOptions::Precompile),
            StatsReportAction::ReportPrecompileStats
        );
        assert_eq!(
            decide_stats_report_action(StatOptions::PipelineCache),
            StatsReportAction::ReportCacheStats
        );
        assert_eq!(compute_purge_cutoff_ns(5_000_000_000, 1000), 4_000_000_000);
    }

    #[test]
    fn precompile_and_label_flows() {
        let mut host = MockHost {
            deserialize_ok: true,
            has_step: true,
            hash: 0xDEAD_BEEF,
            ext_result: Some(true),
            created_handle: false,
            formatted_label: false,
        };
        assert!(execute_precompile(&mut host, true));
        assert!(host.created_handle);

        let (ok, hash) = execute_get_pipeline_label(&mut host, true, true);
        assert!(ok);
        assert_eq!(hash, 0xDEAD_BEEF);
        assert!(host.formatted_label);

        assert_eq!(
            execute_contains_external_format(&mut host, true),
            ExternalFormatResult::HasExternalFormat
        );

        host.has_step = false;
        let (ok, hash) = execute_get_pipeline_label(&mut host, true, true);
        assert!(!ok);
        assert_eq!(hash, 0);

        host.ext_result = None;
        assert_eq!(
            execute_contains_external_format(&mut host, true),
            ExternalFormatResult::Invalid
        );
        assert!(!execute_precompile(&mut host, false));
    }
}
