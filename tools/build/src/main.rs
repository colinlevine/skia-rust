#![forbid(unsafe_code)]

//! Zero-dependency safe Rust bootstrap & build driver for `skia-rust`.
//!
//! Condenses fresh-clone dependency sync (`git-sync-deps`, `fetch-gn`,
//! `fetch-ninja`), GN configuration, Ninja builds, and optional baseline
//! `dm.json` generation for `skia-rewrite/` and `skia-baseline/` into a
//! single idempotent command.
//!
//! Usage:
//!   cargo run --release --manifest-path tools/build/Cargo.toml -- [OPTIONS]

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const CPU_GN_ARGS: &str =
    "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false";

const GANESH_GN_ARGS: &str = "is_debug=false skia_use_fontconfig=false \
    skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=false \
    skia_use_vulkan=true skia_use_gl=true skia_use_egl=true";

const FULL_GN_ARGS: &str = "is_debug=false skia_use_fontconfig=false \
    skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true \
    skia_use_vulkan=true skia_use_gl=true skia_use_egl=true skia_use_dawn=false";

const FULL_DAWN_GN_ARGS: &str = "is_debug=false skia_use_fontconfig=false \
    skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true \
    skia_use_vulkan=true skia_use_dawn=true skia_use_gl=true skia_use_egl=true";

const MACOS_GN_ARGS: &str = "is_debug=false skia_use_metal=true skia_enable_ganesh=true \
    skia_enable_graphite=true skia_use_gl=true skia_use_apple_unicode=true \
    skia_use_dawn=false skia_use_vulkan=false";

const WINDOWS_GN_ARGS: &str = "is_debug=false skia_enable_ganesh=true skia_use_direct3d=true \
    skia_use_gl=true skia_use_vulkan=false skia_use_dawn=false skia_enable_graphite=false \
    skia_use_xps=true";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    Cpu,
    Ganesh,
    Full,
    FullDawn,
    Macos,
    Windows,
}

impl Profile {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "cpu" => Ok(Self::Cpu),
            "ganesh" => Ok(Self::Ganesh),
            "full" | "gpu" => Ok(Self::Full),
            "full-dawn" | "gpu-dawn" => Ok(Self::FullDawn),
            "macos" => Ok(Self::Macos),
            "windows" | "win" => Ok(Self::Windows),
            _ => Err(format!(
                "Unknown --profile '{s}' (expected: cpu, ganesh, full, full-dawn, macos, windows)"
            )),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Ganesh => "ganesh",
            Self::Full => "full",
            Self::FullDawn => "full-dawn",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }

    fn gn_args(self) -> &'static str {
        match self {
            Self::Cpu => CPU_GN_ARGS,
            Self::Ganesh => GANESH_GN_ARGS,
            Self::Full => FULL_GN_ARGS,
            Self::FullDawn => FULL_DAWN_GN_ARGS,
            Self::Macos => MACOS_GN_ARGS,
            Self::Windows => WINDOWS_GN_ARGS,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Config {
    repo_root: PathBuf,
    with_baseline: bool,
    only_baseline: bool,
    profile: Option<Profile>,
    no_dawn: bool,
    targets: Vec<String>,
    out_dir: Option<String>,
    gn_args: Option<String>,
    skip_sync: bool,
    force_sync: bool,
    dry_run: bool,
    show_help: bool,
}

impl Config {
    fn default_with_root(repo_root: PathBuf) -> Self {
        Self {
            repo_root,
            with_baseline: false,
            only_baseline: false,
            profile: None,
            no_dawn: false,
            targets: Vec::new(),
            out_dir: None,
            gn_args: None,
            skip_sync: false,
            force_sync: false,
            dry_run: false,
            show_help: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeState {
    has_externals: bool,
    has_gn: bool,
    has_ninja: bool,
    has_baseline_dm_json: bool,
}

impl TreeState {
    fn probe(tree: &Path, is_windows: bool) -> Self {
        let externals = tree.join("third_party/externals");
        let has_externals = dir_has_non_hidden_entries(&externals);
        let has_gn = if is_windows {
            tree.join("bin/gn.exe").exists()
        } else {
            tree.join("bin/gn").exists()
        };
        let has_ninja = if is_windows {
            tree.join("third_party/ninja/ninja.exe").exists()
        } else {
            tree.join("third_party/ninja/ninja").exists()
        };
        let has_baseline_dm_json = tree.join("out/dm/dm.json").exists();
        Self {
            has_externals,
            has_gn,
            has_ninja,
            has_baseline_dm_json,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HostState {
    is_macos: bool,
    is_windows: bool,
    has_cmake: bool,
    baseline: TreeState,
    rewrite: TreeState,
}

impl HostState {
    fn probe(repo_root: &Path) -> Self {
        let is_windows = cfg!(target_os = "windows");
        Self {
            is_macos: cfg!(target_os = "macos"),
            is_windows,
            has_cmake: find_in_path(if is_windows { "cmake.exe" } else { "cmake" }),
            baseline: TreeState::probe(&repo_root.join("skia-baseline"), is_windows),
            rewrite: TreeState::probe(&repo_root.join("skia-rewrite"), is_windows),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PlannedCmd {
    label: String,
    cwd: PathBuf,
    env: Vec<(String, String)>,
    prepend_path: Option<PathBuf>,
    program: String,
    args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PlanItem {
    Header(String),
    Run(PlannedCmd),
    Skip(String),
    Warn(String),
}

fn default_repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn print_help() {
    println!(
        "\
skia-build — Zero-dependency bootstrap & build driver for skia-rust

USAGE:
  cargo run --release --manifest-path tools/build/Cargo.toml -- [OPTIONS]

PROFILES (matching tools/bench_ab):
  full-dawn  (Linux default) CPU + Codecs + SkSL + Ganesh (Vk/GL/EGL) +
             Graphite (Vk + WebGPU/Dawn). Requires cmake.
  full       Same as full-dawn without Dawn (skia_use_dawn=false; zero CMake).
  ganesh     CPU + Codecs + SkSL + Ganesh (Vk/GL/EGL), no Graphite/Dawn.
  cpu        CPU-only subset matching BASELINE.toml (fast build).
  macos      (macOS default) Metal + Ganesh + Graphite + GL + Apple Unicode.
  windows    (Windows default) Direct3D 12 + Ganesh + GL + DirectWrite/GDI/WIC/XPS.

OPTIONS:
  --with-baseline         Also bootstrap & build skia-baseline/out/Original/dm
                          (CPU profile) and generate skia-baseline/out/dm/dm.json
                          if missing.
  --only-baseline         Only bootstrap & build skia-baseline/ (skips rewrite).
  --profile <NAME>        Build profile: cpu | ganesh | full | full-dawn | macos | windows.
  --no-dawn               Downgrade default full-dawn profile to full (no cmake).
  --target <TARGET>       Ninja target to build (repeatable; default: dm).
                          Examples: dm, skia, viewer.
  --out-dir <REL>         Relative GN output directory (default: out/Rust for
                          rewrite, out/Original for baseline).
  --gn-args <ARGS>        Custom GN args override (replaces default if --profile
                          is omitted, or merges on top of --profile if both given).
  --skip-sync             Skip git-sync-deps / fetch-gn / fetch-ninja even if
                          markers are missing.
  --force-sync            Always run git-sync-deps / fetch-gn / fetch-ninja even
                          if third_party/externals, bin/gn, and ninja exist.
  --dry-run               Print every command that would run without executing.
  --repo-root <DIR>       Override repository root path.
  -h, --help              Show this help message and exit.

EXAMPLES:
  # One-command fresh-clone setup (baseline + full-dawn rewrite):
  cargo run --release --manifest-path tools/build/Cargo.toml -- --with-baseline

  # Build only the Rust rewrite (CPU + Ganesh + Graphite, no Dawn/CMake):
  cargo run --release --manifest-path tools/build/Cargo.toml -- --profile full

  # Fast CPU-only Rust rewrite build:
  cargo run --release --manifest-path tools/build/Cargo.toml -- --profile cpu

  # Preview commands without executing:
  cargo run --release --manifest-path tools/build/Cargo.toml -- --dry-run --with-baseline"
    );
}

fn parse_args_from<I, S>(iter: I, default_root: PathBuf) -> Result<Config, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut cfg = Config::default_with_root(default_root);
    let mut it = iter.into_iter().map(Into::into);

    while let Some(raw) = it.next() {
        let (flag, inline_val) = match raw.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (raw, None),
        };

        let mut take_value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline_val.clone() {
                return Ok(v);
            }
            it.next().ok_or_else(|| format!("{name} requires a value"))
        };

        match flag.as_str() {
            "-h" | "--help" => {
                cfg.show_help = true;
                return Ok(cfg);
            }
            "--with-baseline" => {
                if inline_val.is_some() {
                    return Err("--with-baseline does not take a value".to_string());
                }
                cfg.with_baseline = true;
            }
            "--only-baseline" => {
                if inline_val.is_some() {
                    return Err("--only-baseline does not take a value".to_string());
                }
                cfg.only_baseline = true;
            }
            "--no-dawn" => {
                if inline_val.is_some() {
                    return Err("--no-dawn does not take a value".to_string());
                }
                cfg.no_dawn = true;
            }
            "--skip-sync" => {
                if inline_val.is_some() {
                    return Err("--skip-sync does not take a value".to_string());
                }
                cfg.skip_sync = true;
            }
            "--force-sync" => {
                if inline_val.is_some() {
                    return Err("--force-sync does not take a value".to_string());
                }
                cfg.force_sync = true;
            }
            "--dry-run" => {
                if inline_val.is_some() {
                    return Err("--dry-run does not take a value".to_string());
                }
                cfg.dry_run = true;
            }
            "--profile" => {
                let v = take_value("--profile")?;
                cfg.profile = Some(Profile::parse(&v)?);
            }
            "--target" => {
                let v = take_value("--target")?;
                if v.trim().is_empty() {
                    return Err("--target cannot be empty".to_string());
                }
                cfg.targets.push(v);
            }
            "--out-dir" => {
                let v = take_value("--out-dir")?;
                if v.trim().is_empty() {
                    return Err("--out-dir cannot be empty".to_string());
                }
                cfg.out_dir = Some(v);
            }
            "--gn-args" => {
                let v = take_value("--gn-args")?;
                cfg.gn_args = Some(v);
            }
            "--repo-root" => {
                let v = take_value("--repo-root")?;
                if v.trim().is_empty() {
                    return Err("--repo-root cannot be empty".to_string());
                }
                cfg.repo_root = PathBuf::from(v);
            }
            other => {
                return Err(format!(
                    "Unknown argument '{other}' (run with --help for usage)"
                ));
            }
        }
    }

    if cfg.with_baseline && cfg.only_baseline {
        return Err("--with-baseline and --only-baseline cannot be used together".to_string());
    }
    if cfg.skip_sync && cfg.force_sync {
        return Err("--skip-sync and --force-sync cannot be used together".to_string());
    }

    Ok(cfg)
}

/// Tokenize a GN args string into normalized `key=value` assignments,
/// respecting double-quoted strings and `[...]` lists as well as spaces around `=`.
fn tokenize_gn_args(input: &str) -> Vec<String> {
    let mut raw_tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escape = false;
    let mut bracket_depth: usize = 0;

    for ch in input.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if in_quotes {
            cur.push(ch);
            if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_quotes = true;
                cur.push(ch);
            }
            '[' => {
                bracket_depth += 1;
                cur.push(ch);
            }
            ']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && bracket_depth == 0 => {
                if !cur.is_empty() {
                    raw_tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        raw_tokens.push(cur);
    }

    // Recombine `key`, `=`, `value` (or `key=`, `value` / `key`, `=value`) into `key=value`.
    let mut merged: Vec<String> = Vec::with_capacity(raw_tokens.len());
    let mut i = 0;
    while i < raw_tokens.len() {
        let tok = &raw_tokens[i];
        if tok == "=" {
            if let (Some(prev), Some(next)) = (merged.last_mut(), raw_tokens.get(i + 1)) {
                prev.push('=');
                prev.push_str(next);
                i += 2;
                continue;
            }
        } else if tok.ends_with('=') && !tok.starts_with('=') {
            if let Some(next) = raw_tokens.get(i + 1) {
                merged.push(format!("{tok}{next}"));
                i += 2;
                continue;
            }
        } else if tok.starts_with('=') && tok.len() > 1 {
            if let Some(prev) = merged.last_mut() {
                prev.push_str(tok);
                i += 1;
                continue;
            }
        }
        merged.push(tok.clone());
        i += 1;
    }

    merged
}

/// Merge `overlay` GN args on top of `base` GN args without duplicate keys.
fn merge_gn_args(base: &str, overlay: &str) -> String {
    let mut entries: Vec<(Option<String>, String)> = tokenize_gn_args(base)
        .into_iter()
        .map(|tok| {
            let key = tok.split_once('=').map(|(k, _)| k.to_string());
            (key, tok)
        })
        .collect();

    for tok in tokenize_gn_args(overlay) {
        if let Some((k, _)) = tok.split_once('=') {
            if let Some(existing) = entries.iter_mut().find(|(ek, _)| ek.as_deref() == Some(k)) {
                existing.1 = tok;
            } else {
                entries.push((Some(k.to_string()), tok));
            }
        } else {
            entries.push((None, tok));
        }
    }

    entries
        .into_iter()
        .map(|(_, tok)| tok)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns true if the resolved GN args enable `skia_use_dawn=true`.
fn gn_args_enables_dawn(gn_args: &str) -> bool {
    let mut enabled = false;
    for tok in tokenize_gn_args(gn_args) {
        if let Some((k, v)) = tok.split_once('=') {
            if k == "skia_use_dawn" {
                enabled = v == "true";
            }
        }
    }
    enabled
}

/// Resolve the effective profile label and GN args for `skia-rewrite/`.
fn resolve_rewrite_gn_args(cfg: &Config, is_macos: bool, is_windows: bool) -> (String, String) {
    // If `--gn-args` is given without `--profile`, use it as a full custom override.
    if cfg.profile.is_none() {
        if let Some(custom) = &cfg.gn_args {
            return ("custom".to_string(), custom.trim().to_string());
        }
    }

    let mut profile = match cfg.profile {
        Some(p) => p,
        None if is_macos => Profile::Macos,
        None if is_windows => Profile::Windows,
        None => Profile::FullDawn,
    };

    if cfg.no_dawn && profile == Profile::FullDawn {
        profile = Profile::Full;
    }

    let base = profile.gn_args();
    let resolved = match &cfg.gn_args {
        Some(extra) if !extra.trim().is_empty() => merge_gn_args(base, extra),
        _ => base.to_string(),
    };
    let label = if cfg.gn_args.is_some() {
        format!("{}+custom", profile.label())
    } else {
        profile.label().to_string()
    };
    (label, resolved)
}

/// Resolve the effective profile label and GN args for `skia-baseline/`.
fn resolve_baseline_gn_args(cfg: &Config) -> (String, String) {
    // In `--with-baseline` mode, baseline always uses the pinned CPU profile so
    // `skia-baseline/out/Original/dm` matches `BASELINE.toml`.
    if !cfg.only_baseline {
        return (Profile::Cpu.label().to_string(), CPU_GN_ARGS.to_string());
    }

    if cfg.profile.is_none() {
        if let Some(custom) = &cfg.gn_args {
            return ("custom".to_string(), custom.trim().to_string());
        }
    }

    let mut profile = cfg.profile.unwrap_or(Profile::Cpu);
    if cfg.no_dawn && profile == Profile::FullDawn {
        profile = Profile::Full;
    }

    let base = profile.gn_args();
    let resolved = match &cfg.gn_args {
        Some(extra) if !extra.trim().is_empty() => merge_gn_args(base, extra),
        _ => base.to_string(),
    };
    let label = if cfg.gn_args.is_some() {
        format!("{}+custom", profile.label())
    } else {
        profile.label().to_string()
    };
    (label, resolved)
}

fn plan_sync_steps(
    tree_name: &str,
    tree_path: &Path,
    state: &TreeState,
    cfg: &Config,
    items: &mut Vec<PlanItem>,
) {
    if cfg.skip_sync {
        items.push(PlanItem::Skip(format!(
            "{tree_name}: sync steps skipped (--skip-sync)"
        )));
        return;
    }

    if cfg.force_sync || !state.has_externals {
        items.push(PlanItem::Run(PlannedCmd {
            label: format!("{tree_name}: sync third_party/externals"),
            cwd: tree_path.to_path_buf(),
            env: vec![("GIT_SYNC_DEPS_SKIP_EMSDK".to_string(), "1".to_string())],
            prepend_path: None,
            program: "python3".to_string(),
            args: vec!["tools/git-sync-deps".to_string(), "--deep".to_string()],
        }));
    } else {
        items.push(PlanItem::Skip(format!(
            "{tree_name}/third_party/externals already populated (use --force-sync to re-run)"
        )));
    }

    if cfg.force_sync || !state.has_gn {
        items.push(PlanItem::Run(PlannedCmd {
            label: format!("{tree_name}: fetch gn"),
            cwd: tree_path.to_path_buf(),
            env: Vec::new(),
            prepend_path: None,
            program: "python3".to_string(),
            args: vec!["bin/fetch-gn".to_string()],
        }));
    } else {
        items.push(PlanItem::Skip(format!(
            "{tree_name}/bin/gn already present"
        )));
    }

    if cfg.force_sync || !state.has_ninja {
        items.push(PlanItem::Run(PlannedCmd {
            label: format!("{tree_name}: fetch ninja"),
            cwd: tree_path.to_path_buf(),
            env: Vec::new(),
            prepend_path: None,
            program: "python3".to_string(),
            args: vec!["bin/fetch-ninja".to_string()],
        }));
    } else {
        items.push(PlanItem::Skip(format!(
            "{tree_name}/third_party/ninja/ninja already present"
        )));
    }
}

fn plan_gn_and_ninja(
    tree_name: &str,
    tree_path: &Path,
    out_dir: &str,
    gn_args: &str,
    targets: &[String],
    is_windows: bool,
    items: &mut Vec<PlanItem>,
) {
    let gn_prog = if is_windows {
        tree_path.join("bin").join("gn.exe").display().to_string()
    } else {
        "./bin/gn".to_string()
    };
    let ninja_prog = if is_windows {
        tree_path
            .join("third_party")
            .join("ninja")
            .join("ninja.exe")
            .display()
            .to_string()
    } else {
        "./third_party/ninja/ninja".to_string()
    };

    items.push(PlanItem::Run(PlannedCmd {
        label: format!("{tree_name}: gn gen {out_dir}"),
        cwd: tree_path.to_path_buf(),
        env: Vec::new(),
        prepend_path: None,
        program: gn_prog,
        args: vec![
            "gen".to_string(),
            out_dir.to_string(),
            format!("--args={gn_args}"),
        ],
    }));

    let mut ninja_args = vec!["-C".to_string(), out_dir.to_string()];
    ninja_args.extend(targets.iter().cloned());

    items.push(PlanItem::Run(PlannedCmd {
        label: format!("{tree_name}: ninja -C {out_dir} {}", targets.join(" ")),
        cwd: tree_path.to_path_buf(),
        env: Vec::new(),
        prepend_path: Some(tree_path.join("third_party/ninja")),
        program: ninja_prog,
        args: ninja_args,
    }));
}

fn missing_cmake_message() -> String {
    "Dawn (`skia_use_dawn=true`, enabled by `--profile full-dawn`) requires `cmake`, \
     which was not found on PATH.\n\
     Options:\n\
       1. Install CMake + XCB dev headers (Ubuntu/Debian): sudo apt install cmake libx11-xcb-dev\n\
       2. Build full CPU + Ganesh + Graphite without Dawn (zero CMake): pass `--profile full` or `--no-dawn`\n\
       3. Fast CPU-only build: pass `--profile cpu`"
        .to_string()
}

fn build_plan(cfg: &Config, host: &HostState) -> Result<Vec<PlanItem>, String> {
    let mut items = Vec::new();
    let default_targets = vec!["dm".to_string()];

    let build_baseline = cfg.with_baseline || cfg.only_baseline;
    let build_rewrite = !cfg.only_baseline;

    // 1. Optional baseline tree (`skia-baseline/`)
    if build_baseline {
        let baseline_dir = cfg.repo_root.join("skia-baseline");
        let (profile_label, gn_args) = resolve_baseline_gn_args(cfg);

        if gn_args_enables_dawn(&gn_args) && !host.has_cmake {
            if cfg.dry_run {
                items.push(PlanItem::Warn(missing_cmake_message()));
            } else {
                return Err(missing_cmake_message());
            }
        }

        let baseline_out_dir = if cfg.only_baseline {
            cfg.out_dir.as_deref().unwrap_or("out/Original")
        } else {
            "out/Original"
        };
        let baseline_targets: &[String] = if cfg.only_baseline && !cfg.targets.is_empty() {
            &cfg.targets
        } else {
            &default_targets
        };

        items.push(PlanItem::Header(format!(
            "skia-baseline (profile: {profile_label}, out: {baseline_out_dir}, targets: {})",
            baseline_targets.join(", ")
        )));

        plan_sync_steps(
            "skia-baseline",
            &baseline_dir,
            &host.baseline,
            cfg,
            &mut items,
        );
        plan_gn_and_ninja(
            "skia-baseline",
            &baseline_dir,
            baseline_out_dir,
            &gn_args,
            baseline_targets,
            host.is_windows,
            &mut items,
        );

        let builds_dm = baseline_targets.iter().any(|t| t == "dm");
        if builds_dm {
            if !host.baseline.has_baseline_dm_json {
                let dm_prog = if host.is_windows {
                    baseline_dir
                        .join(baseline_out_dir)
                        .join("dm.exe")
                        .display()
                        .to_string()
                } else {
                    format!("./{baseline_out_dir}/dm")
                };
                items.push(PlanItem::Run(PlannedCmd {
                    label: "skia-baseline: generate reference out/dm/dm.json".to_string(),
                    cwd: baseline_dir,
                    env: Vec::new(),
                    prepend_path: None,
                    program: dm_prog,
                    args: vec![
                        "--src".to_string(),
                        "gm".to_string(),
                        "tests".to_string(),
                        "--nogpu".to_string(),
                        "--config".to_string(),
                        "8888".to_string(),
                        "--writePath".to_string(),
                        "out/dm".to_string(),
                    ],
                }));
            } else {
                items.push(PlanItem::Skip(
                    "skia-baseline/out/dm/dm.json already exists".to_string(),
                ));
            }
        }
    }

    // 2. Active Rust rewrite tree (`skia-rewrite/`)
    if build_rewrite {
        let rewrite_dir = cfg.repo_root.join("skia-rewrite");
        let (profile_label, gn_args) =
            resolve_rewrite_gn_args(cfg, host.is_macos, host.is_windows);

        if gn_args_enables_dawn(&gn_args) && !host.has_cmake {
            if cfg.dry_run {
                items.push(PlanItem::Warn(missing_cmake_message()));
            } else {
                return Err(missing_cmake_message());
            }
        }

        let rewrite_out_dir = cfg.out_dir.as_deref().unwrap_or("out/Rust");
        let rewrite_targets: &[String] = if cfg.targets.is_empty() {
            &default_targets
        } else {
            &cfg.targets
        };

        items.push(PlanItem::Header(format!(
            "skia-rewrite (profile: {profile_label}, out: {rewrite_out_dir}, targets: {})",
            rewrite_targets.join(", ")
        )));

        plan_sync_steps(
            "skia-rewrite",
            &rewrite_dir,
            &host.rewrite,
            cfg,
            &mut items,
        );
        plan_gn_and_ninja(
            "skia-rewrite",
            &rewrite_dir,
            rewrite_out_dir,
            &gn_args,
            rewrite_targets,
            host.is_windows,
            &mut items,
        );
    }

    Ok(items)
}

fn dir_has_non_hidden_entries(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .map(|name| !name.starts_with('.'))
            .unwrap_or(true)
    })
}

fn find_in_path(binary: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return true;
        }
    }
    false
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '+' | ',')
        })
    {
        return s.to_string();
    }
    if let Some(rest) = s.strip_prefix("--args=") {
        let escaped = rest.replace('\'', "'\\''");
        return format!("--args='{escaped}'");
    }
    let escaped = s.replace('\'', "'\\''");
    format!("'{escaped}'")
}

fn format_cmd_line(cmd: &PlannedCmd) -> String {
    let mut parts = Vec::new();
    for (k, v) in &cmd.env {
        parts.push(format!("{k}={}", shell_quote(v)));
    }
    if let Some(prefix) = &cmd.prepend_path {
        parts.push(format!("PATH=\"{}:$PATH\"", prefix.display()));
    }
    parts.push(shell_quote(&cmd.program));
    for a in &cmd.args {
        parts.push(shell_quote(a));
    }
    parts.join(" ")
}

fn prepend_to_env_path(prefix: &Path) -> Result<OsString, String> {
    let mut paths = vec![prefix.to_path_buf()];
    if let Some(existing) = env::var_os("PATH") {
        for p in env::split_paths(&existing) {
            if p != prefix {
                paths.push(p);
            }
        }
    }
    env::join_paths(paths).map_err(|e| format!("Failed to construct PATH: {e}"))
}

fn execute_plan(items: &[PlanItem], dry_run: bool) -> Result<(), String> {
    for item in items {
        match item {
            PlanItem::Header(title) => {
                println!("\n=== {title} ===");
            }
            PlanItem::Warn(msg) => {
                eprintln!("[warn] {msg}");
            }
            PlanItem::Skip(msg) => {
                println!("[skip] {msg}");
            }
            PlanItem::Run(cmd) => {
                let rendered = format_cmd_line(cmd);
                if dry_run {
                    println!("[dry-run] (cd {} && {rendered})", cmd.cwd.display());
                    continue;
                }

                println!("[run] {}", cmd.label);
                println!("      (cd {} && {rendered})", cmd.cwd.display());

                let mut process = Command::new(&cmd.program);
                process.current_dir(&cmd.cwd);
                process.args(&cmd.args);
                for (k, v) in &cmd.env {
                    process.env(k, v);
                }
                if let Some(prefix) = &cmd.prepend_path {
                    process.env("PATH", prepend_to_env_path(prefix)?);
                }

                let status = process.status().map_err(|e| {
                    format!(
                        "Failed to launch '{}' in {}: {e}",
                        cmd.program,
                        cmd.cwd.display()
                    )
                })?;

                if !status.success() {
                    let code = status
                        .code()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "signal".to_string());
                    return Err(format!("Step '{}' failed (exit {code})", cmd.label));
                }
            }
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let cfg = parse_args_from(env::args().skip(1), default_repo_root())?;
    if cfg.show_help {
        print_help();
        return Ok(());
    }

    let host = HostState::probe(&cfg.repo_root);
    let plan = build_plan(&cfg, &host)?;
    execute_plan(&plan, cfg.dry_run)?;

    if cfg.dry_run {
        println!("\n[dry-run] No commands were executed.");
    } else {
        println!("\nBuild complete.");
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_host(is_macos: bool, has_cmake: bool) -> HostState {
        let empty = TreeState {
            has_externals: false,
            has_gn: false,
            has_ninja: false,
            has_baseline_dm_json: false,
        };
        HostState {
            is_macos,
            is_windows: false,
            has_cmake,
            baseline: empty.clone(),
            rewrite: empty,
        }
    }

    fn ready_host(is_macos: bool, has_cmake: bool) -> HostState {
        let ready = TreeState {
            has_externals: true,
            has_gn: true,
            has_ninja: true,
            has_baseline_dm_json: true,
        };
        HostState {
            is_macos,
            is_windows: false,
            has_cmake,
            baseline: ready.clone(),
            rewrite: ready,
        }
    }

    fn run_cmds(items: &[PlanItem]) -> Vec<&PlannedCmd> {
        items
            .iter()
            .filter_map(|i| match i {
                PlanItem::Run(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn parses_profiles_and_flags() {
        let cfg = parse_args_from(
            [
                "--with-baseline",
                "--profile",
                "full",
                "--target",
                "dm",
                "--target",
                "viewer",
                "--out-dir",
                "out/Custom",
                "--force-sync",
                "--dry-run",
            ],
            PathBuf::from("/repo"),
        )
        .unwrap();

        assert!(cfg.with_baseline);
        assert!(!cfg.only_baseline);
        assert_eq!(cfg.profile, Some(Profile::Full));
        assert_eq!(cfg.targets, vec!["dm", "viewer"]);
        assert_eq!(cfg.out_dir.as_deref(), Some("out/Custom"));
        assert!(cfg.force_sync);
        assert!(cfg.dry_run);
    }

    #[test]
    fn rejects_conflicting_and_unknown_flags() {
        assert!(
            parse_args_from(["--with-baseline", "--only-baseline"], PathBuf::from("/r")).is_err()
        );
        assert!(parse_args_from(["--skip-sync", "--force-sync"], PathBuf::from("/r")).is_err());
        assert!(parse_args_from(["--profile", "nope"], PathBuf::from("/r")).is_err());
        assert!(parse_args_from(["--unknown-flag"], PathBuf::from("/r")).is_err());
    }

    #[test]
    fn profile_gn_args_match_bench_ab_and_macos() {
        assert_eq!(
            Profile::Cpu.gn_args(),
            "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false"
        );
        assert!(Profile::Ganesh.gn_args().contains("skia_enable_ganesh=true"));
        assert!(Profile::Ganesh.gn_args().contains("skia_enable_graphite=false"));
        assert!(Profile::Full.gn_args().contains("skia_use_dawn=false"));
        assert!(Profile::FullDawn.gn_args().contains("skia_use_dawn=true"));
        assert!(Profile::Macos.gn_args().contains("skia_use_metal=true"));
        assert!(Profile::Macos.gn_args().contains("skia_use_apple_unicode=true"));
        assert!(Profile::Macos.gn_args().contains("skia_use_dawn=false"));
    }

    #[test]
    fn linux_default_is_full_dawn_and_no_dawn_switches_to_full() {
        let cfg = parse_args_from(Vec::<&str>::new(), PathBuf::from("/repo")).unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg, false, false);
        assert_eq!(label, "full-dawn");
        assert!(gn_args_enables_dawn(&args));

        let cfg_no_dawn = parse_args_from(["--no-dawn"], PathBuf::from("/repo")).unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg_no_dawn, false, false);
        assert_eq!(label, "full");
        assert!(!gn_args_enables_dawn(&args));
    }

    #[test]
    fn macos_and_windows_auto_defaults_and_override() {
        let cfg = parse_args_from(Vec::<&str>::new(), PathBuf::from("/repo")).unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg, true, false);
        assert_eq!(label, "macos");
        assert_eq!(args, MACOS_GN_ARGS);

        let (label, args) = resolve_rewrite_gn_args(&cfg, false, true);
        assert_eq!(label, "windows");
        assert_eq!(args, WINDOWS_GN_ARGS);

        // Explicit --profile overrides OS auto-default.
        let cfg_cpu = parse_args_from(["--profile", "cpu"], PathBuf::from("/repo")).unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg_cpu, true, false);
        assert_eq!(label, "cpu");
        assert_eq!(args, CPU_GN_ARGS);

        // Standalone --gn-args overrides OS auto-default completely.
        let cfg_custom =
            parse_args_from(["--gn-args", "is_debug=true skia_use_gl=false"], PathBuf::from("/r"))
                .unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg_custom, true, false);
        assert_eq!(label, "custom");
        assert_eq!(args, "is_debug=true skia_use_gl=false");
    }

    #[test]
    fn gn_args_overlay_merges_without_duplicates() {
        let cfg = parse_args_from(
            [
                "--profile",
                "full",
                "--gn-args",
                "is_debug = true extra_cflags = [\"-O1\", \"-g\"]",
            ],
            PathBuf::from("/repo"),
        )
        .unwrap();
        let (label, args) = resolve_rewrite_gn_args(&cfg, false, false);
        assert_eq!(label, "full+custom");
        assert!(args.contains("is_debug=true"));
        assert!(!args.contains("is_debug=false"));
        assert!(args.contains("extra_cflags=[\"-O1\", \"-g\"]"));
        assert!(args.contains("skia_use_dawn=false"));
    }

    #[test]
    fn fresh_clone_with_baseline_plans_all_steps_and_path_prepend() {
        let cfg = parse_args_from(["--with-baseline"], PathBuf::from("/repo")).unwrap();
        let host = fresh_host(false, true);
        let plan = build_plan(&cfg, &host).unwrap();
        let cmds = run_cmds(&plan);

        // Baseline: git-sync-deps, fetch-gn, fetch-ninja, gn gen, ninja, dm.json (6)
        // Rewrite:  git-sync-deps, fetch-gn, fetch-ninja, gn gen, ninja (5)
        assert_eq!(cmds.len(), 11);

        // Baseline sync + build + dm.json
        assert_eq!(cmds[0].cwd, PathBuf::from("/repo/skia-baseline"));
        assert_eq!(
            cmds[0].env,
            vec![("GIT_SYNC_DEPS_SKIP_EMSDK".to_string(), "1".to_string())]
        );
        assert_eq!(cmds[3].args[0..2], ["gen", "out/Original"]);
        assert_eq!(cmds[3].args[2], format!("--args={CPU_GN_ARGS}"));
        assert_eq!(
            cmds[4].prepend_path,
            Some(PathBuf::from("/repo/skia-baseline/third_party/ninja"))
        );
        assert_eq!(cmds[5].program, "./out/Original/dm");
        assert_eq!(
            cmds[5].args,
            vec!["--src", "gm", "tests", "--nogpu", "--config", "8888", "--writePath", "out/dm"]
        );

        // Rewrite sync + build
        assert_eq!(cmds[6].cwd, PathBuf::from("/repo/skia-rewrite"));
        assert_eq!(cmds[9].args[0..2], ["gen", "out/Rust"]);
        assert_eq!(cmds[9].args[2], format!("--args={FULL_DAWN_GN_ARGS}"));
        assert_eq!(
            cmds[10].prepend_path,
            Some(PathBuf::from("/repo/skia-rewrite/third_party/ninja"))
        );
        assert_eq!(cmds[10].args, vec!["-C", "out/Rust", "dm"]);
    }

    #[test]
    fn idempotent_when_markers_present_and_force_sync_overrides() {
        let cfg = parse_args_from(["--with-baseline"], PathBuf::from("/repo")).unwrap();
        let host = ready_host(false, true);
        let plan = build_plan(&cfg, &host).unwrap();
        let cmds = run_cmds(&plan);

        // Only gn gen + ninja for baseline (2) and gn gen + ninja for rewrite (2).
        assert_eq!(cmds.len(), 4);
        assert_eq!(cmds[0].program, "./bin/gn");
        assert_eq!(cmds[1].program, "./third_party/ninja/ninja");
        assert_eq!(cmds[2].program, "./bin/gn");
        assert_eq!(cmds[3].program, "./third_party/ninja/ninja");

        // --force-sync forces all 3 sync steps on both trees (+6 commands = 10; dm.json still skipped).
        let cfg_force =
            parse_args_from(["--with-baseline", "--force-sync"], PathBuf::from("/repo")).unwrap();
        let plan_force = build_plan(&cfg_force, &host).unwrap();
        assert_eq!(run_cmds(&plan_force).len(), 10);
    }

    #[test]
    fn skip_sync_skips_even_when_markers_missing() {
        let cfg = parse_args_from(["--skip-sync", "--profile", "cpu"], PathBuf::from("/repo"))
            .unwrap();
        let host = fresh_host(false, false);
        let plan = build_plan(&cfg, &host).unwrap();
        let cmds = run_cmds(&plan);

        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0].program, "./bin/gn");
        assert_eq!(cmds[1].program, "./third_party/ninja/ninja");
    }

    #[test]
    fn missing_cmake_fails_on_full_dawn_but_allows_full_and_warns_in_dry_run() {
        let host_no_cmake = ready_host(false, false);

        // Real run with full-dawn fails with actionable message.
        let cfg_dawn = parse_args_from(Vec::<&str>::new(), PathBuf::from("/repo")).unwrap();
        let err = build_plan(&cfg_dawn, &host_no_cmake).unwrap_err();
        assert!(err.contains("cmake"));
        assert!(err.contains("--profile full"));

        // Dry-run warns instead of aborting so user can inspect the full plan.
        let cfg_dry = parse_args_from(["--dry-run"], PathBuf::from("/repo")).unwrap();
        let plan_dry = build_plan(&cfg_dry, &host_no_cmake).unwrap();
        assert!(plan_dry.iter().any(|i| matches!(i, PlanItem::Warn(_))));

        // --profile full succeeds without cmake.
        let cfg_full = parse_args_from(["--profile", "full"], PathBuf::from("/repo")).unwrap();
        assert!(build_plan(&cfg_full, &host_no_cmake).is_ok());
    }

    #[test]
    fn only_baseline_builds_only_baseline_tree() {
        let cfg = parse_args_from(
            ["--only-baseline", "--out-dir", "out/BaseTest"],
            PathBuf::from("/repo"),
        )
        .unwrap();
        let host = fresh_host(false, false);
        let plan = build_plan(&cfg, &host).unwrap();
        let cmds = run_cmds(&plan);

        assert!(cmds
            .iter()
            .all(|c| c.cwd == PathBuf::from("/repo/skia-baseline")));
        assert_eq!(cmds.len(), 6);
        assert_eq!(cmds[3].args[1], "out/BaseTest");
        assert_eq!(cmds[5].program, "./out/BaseTest/dm");
    }
}
