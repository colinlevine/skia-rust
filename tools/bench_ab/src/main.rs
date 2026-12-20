#![forbid(unsafe_code)]

//! Safe Rust A/B performance benchmarking harness for `skia-rust`.
//!
//! Compares `skia-baseline/` (untouched upstream C++ Skia, never written to)
//! against `skia-rewrite/` (safe Rust rewrite) — or across historical milestone
//! git tags via temporary detached `/tmp` worktrees without touching `main` —
//! under fixed, explicitly named GN build profiles:
//!
//!   - `cpu` (default): `is_debug=false skia_use_fontconfig=false
//!       skia_use_system_freetype2=false skia_use_gl=false`
//!       CPU-only subset matching `BASELINE.toml` & Phases 1–3.
//!   - `full`: `is_debug=false skia_use_fontconfig=false
//!       skia_use_system_freetype2=false skia_enable_ganesh=true
//!       skia_enable_graphite=true skia_use_vulkan=true skia_use_gl=true
//!       skia_use_egl=true skia_use_dawn=false`
//!       Single combined `libskia.a` with CPU + Codecs + SkSL + Ganesh
//!       (Vk/GL/EGL) + Graphite (Vk) + PDF/SVG (without third-party Dawn CMake).
//!   - `full-dawn`: Same combined `libskia.a` with `skia_use_dawn=true`
//!       (adds third-party Dawn CMake and Graphite WebGPU/Dawn runtime support).
//!
//! Usage:
//!   cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- [OPTIONS]

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const CPU_GN_ARGS: &str =
    "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false";

const GANESH_GN_ARGS: &str =
    "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false \
     skia_enable_ganesh=true skia_enable_graphite=false skia_use_vulkan=true \
     skia_use_gl=true skia_use_egl=true";

const GPU_GN_ARGS: &str =
    "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false \
     skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true \
     skia_use_gl=true skia_use_egl=true skia_use_dawn=false";

const GPU_DAWN_GN_ARGS: &str =
    "is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false \
     skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true \
     skia_use_gl=true skia_use_egl=true skia_use_dawn=true";

const DEFAULT_SWEEP_TAGS: &[&str] = &[
    "phase1-complete",
    "phase2-complete",
    "phase3-complete",
    "phase4a-complete",
    "phase4-complete",
    "phase5-complete",
    "phase5.5-complete",
    "phase6a-complete",
    "phase6-complete",
    "phase7a-complete",
    "phase7b-complete",
    "phase7-complete",
];

const EXTERNAL_SYMLINK_PATHS: &[&str] = &[
    "bin/gn",
    "buildtools",
    "third_party/externals",
    "third_party/gn",
    "third_party/ninja",
];

const GPU_ENV: &[(&str, &str)] = &[
    ("LP_NUM_THREADS", "1"),
    (
        "VK_ICD_FILENAMES",
        "/usr/share/vulkan/icd.d/lvp_icd.x86_64.json",
    ),
    ("LIBGL_ALWAYS_SOFTWARE", "1"),
    ("EGL_PLATFORM", "surfaceless"),
];

const EXCLUDES_CPU: &[&str] = &["~^graphite-replay$", "~^graphitestart$"];

const EXCLUDES_PHASE5_SINK: &[&str] = &[
    "~^graphite-replay$",
    "~^graphitestart$",
    "~^rectangle_texture$",
    "~^render_to_mipmapped_yuv_image_planes$",
    "~^wacky_yuv_formats_fromimages$",
    "~^wacky_yuv_formats_limited_fromimages$",
    "~^ycbcrimage$",
];

const PHASE5_MODULE_ARCHIVES: &[&str] = &[
    "libskcms.a",
    "libbentleyottmann.a",
    "libjsonreader.a",
    "libskresources.a",
    "libskunicode_core.a",
    "libskunicode_icu.a",
    "libskshaper.a",
    "libskparagraph.a",
    "libsksg.a",
    "libsvg.a",
    "libskottie.a",
];

const EXCLUDES_GANESH: &[&str] = &[
    "~^graphite-replay$",
    "~^graphitestart$",
    "~^wacky_yuv_formats_fromimages$",
    "~^wacky_yuv_formats_limited_fromimages$",
];

const EXCLUDES_GRAPHITE: &[&str] = &[
    "~^PlusMergesAA$",
    "~^aaxfermodes$",
    "~^dstreadshuffle$",
    "~^pathops_blend$",
    "~^pictures$",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    Cpu,
    Ganesh,
    Full,
    FullDawn,
    Custom,
}

impl Profile {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "cpu" => Ok(Self::Cpu),
            "ganesh" => Ok(Self::Ganesh),
            "full" | "gpu" => Ok(Self::Full),
            "full-dawn" | "gpu-dawn" => Ok(Self::FullDawn),
            _ => Err(format!(
                "Unknown --profile '{s}' (expected: cpu, ganesh, full, full-dawn)"
            )),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Ganesh => "ganesh",
            Self::Full => "full",
            Self::FullDawn => "full-dawn",
            Self::Custom => "custom",
        }
    }

    fn default_gn_args(self) -> &'static str {
        match self {
            Self::Cpu => CPU_GN_ARGS,
            Self::Ganesh => GANESH_GN_ARGS,
            Self::Full => GPU_GN_ARGS,
            Self::FullDawn => GPU_DAWN_GN_ARGS,
            Self::Custom => CPU_GN_ARGS,
        }
    }
}

struct Config {
    repo_root: PathBuf,
    profile: Profile,
    gn_args: String,
    runs: usize,
    cooldown_secs: u64,
    standalone_rust: bool,
    run_sizes: bool,
    run_exec: bool,
    run_hw_gpu: bool,
    gpu_adapter: Option<String>,
    run_phase5_exec: bool,
    run_clean_libskia: bool,
    run_clean_dm: bool,
    run_incr: bool,
    sweep_tags: Vec<String>,
    tmp_root: PathBuf,
    json_out: Option<PathBuf>,
}

fn parse_args() -> Result<Config, String> {
    let default_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let mut cfg = Config {
        repo_root: default_root,
        profile: Profile::Cpu,
        gn_args: CPU_GN_ARGS.to_string(),
        runs: 3,
        cooldown_secs: 15,
        standalone_rust: true,
        run_sizes: false,
        run_exec: false,
        run_hw_gpu: false,
        gpu_adapter: None,
        run_phase5_exec: false,
        run_clean_libskia: false,
        run_clean_dm: false,
        run_incr: false,
        sweep_tags: Vec::new(),
        tmp_root: PathBuf::from("/tmp/skia-rs-bench-ab"),
        json_out: None,
    };

    let mut any_section = false;
    let mut custom_gn = false;
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--repo-root" => {
                cfg.repo_root = PathBuf::from(it.next().ok_or("--repo-root requires a value")?);
            }
            "--profile" => {
                let s = it.next().ok_or("--profile requires a value")?;
                cfg.profile = Profile::parse(&s)?;
                if !custom_gn {
                    cfg.gn_args = cfg.profile.default_gn_args().to_string();
                }
            }
            "--gn-args" => {
                cfg.gn_args = it.next().ok_or("--gn-args requires a value")?;
                cfg.profile = Profile::Custom;
                custom_gn = true;
            }
            "--runs" => {
                let s = it.next().ok_or("--runs requires a value")?;
                cfg.runs = s
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --runs: {s}"))?;
                if cfg.runs == 0 {
                    return Err("--runs must be >= 1".to_string());
                }
            }
            "--cooldown-secs" => {
                let s = it.next().ok_or("--cooldown-secs requires a value")?;
                cfg.cooldown_secs = s
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid --cooldown-secs: {s}"))?;
            }
            "--no-standalone-rust" => {
                cfg.standalone_rust = false;
            }
            "--tmp-root" => {
                cfg.tmp_root = PathBuf::from(it.next().ok_or("--tmp-root requires a value")?);
            }
            "--json" => {
                cfg.json_out = Some(PathBuf::from(it.next().ok_or("--json requires a value")?));
            }
            "--sizes" => {
                cfg.run_sizes = true;
                any_section = true;
            }
            "--exec" => {
                cfg.run_exec = true;
                any_section = true;
            }
            "--hw-gpu" => {
                cfg.run_hw_gpu = true;
                any_section = true;
            }
            "--gpu-adapter" => {
                cfg.gpu_adapter = Some(it.next().ok_or("--gpu-adapter requires a value")?);
            }
            "--modules-exec" | "--phase5-exec" => {
                cfg.run_phase5_exec = true;
                any_section = true;
            }
            "--clean-libskia" => {
                cfg.run_clean_libskia = true;
                any_section = true;
            }
            "--clean-dm" => {
                cfg.run_clean_dm = true;
                any_section = true;
            }
            "--incr" => {
                cfg.run_incr = true;
                any_section = true;
            }
            "--sweep-tags" => {
                let s = it.next().ok_or("--sweep-tags requires comma-separated tags")?;
                cfg.sweep_tags = s
                    .split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(String::from)
                    .collect();
                if cfg.sweep_tags.is_empty() {
                    return Err("--sweep-tags cannot be empty".to_string());
                }
                any_section = true;
            }
            "--sweep-all" => {
                cfg.sweep_tags = DEFAULT_SWEEP_TAGS.iter().map(|s| (*s).to_string()).collect();
                any_section = true;
            }
            "--all" => {
                cfg.run_sizes = true;
                cfg.run_exec = true;
                cfg.run_clean_libskia = true;
                cfg.run_clean_dm = true;
                cfg.run_incr = true;
                any_section = true;
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }

    if !any_section {
        cfg.run_sizes = true;
        cfg.run_exec = true;
        cfg.run_clean_libskia = true;
        cfg.run_incr = true;
    }

    Ok(cfg)
}

fn print_help() {
    println!(
        "Usage: bench-ab [OPTIONS]\n\
         \n\
         Profiles:\n\
           --profile cpu          CPU-only subset (Phases 1-3 GN args, skia_use_gl=false)\n\
           --profile ganesh       CPU + Ganesh GPU libskia.a (Vk/GL/EGL, no Graphite/Dawn — Phase 4A args)\n\
           --profile full         Combined CPU + GPU libskia.a (Ganesh + Graphite Vk/GL/EGL, no Dawn)\n\
           --profile full-dawn    Combined CPU + GPU libskia.a + third-party Dawn CMake\n\
           --gn-args STRING       Override GN args directly (marks profile as custom)\n\
         \n\
         Sections (default if none specified: --sizes --exec --clean-libskia --incr):\n\
           --sizes                Compare unstripped/stripped dm, libskia.a, libskia_rs_ffi.a, and Phase 5 module archives\n\
           --exec                 Run execution time & peak RSS benchmarks for active profile (software GPU drivers)\n\
           --hw-gpu               Run real hardware GPU benchmarks (WSL2 Mesa D3D12 or native Linux DRI)\n\
           --modules-exec         Run module/export execution workloads (lottie, svg-dom, pdf, svg-write, paragraph; alias: --phase5-exec)\n\
           --clean-libskia        Clean parallel gn + ninja libskia.a build time & archive sizes\n\
           --clean-dm             Clean parallel gn + ninja dm build time\n\
           --incr                 Incremental single-file dm rebuild times (.cpp vs root/leaf .rs)\n\
           --sweep-tags T1,T2,..  Clean libskia.a + sizes across baseline and git tags via /tmp worktrees\n\
           --sweep-all            Shortcut for --sweep-tags phase1-complete,phase2-complete,phase3-complete,phase4a-complete,phase4-complete\n\
           --all                  Run sizes, exec, clean-libskia, clean-dm, and incr\n\
         \n\
         Options:\n\
           --gpu-adapter NAME     Select WSL2 Mesa D3D12 adapter (e.g. NVIDIA, Intel) for --hw-gpu\n\
           --runs N               Runs per median exec workload (default: 3)\n\
           --cooldown-secs N      Cooldown seconds between clean builds (default: 15)\n\
           --no-standalone-rust   Skip standalone clean `cargo build --release` timing\n\
           --json PATH            Write machine-readable JSON summary to PATH\n\
           --repo-root PATH       Repository root path\n\
           --tmp-root PATH        Temp directory for isolated builds (default: /tmp/skia-rs-bench-ab)"
    );
}

fn format_delta(base: f64, rust: f64) -> String {
    if base <= 0.0 {
        return "—".to_string();
    }
    let pct = ((rust - base) / base) * 100.0;
    format!("{pct:+.1}%")
}

fn format_mb(bytes: u64) -> String {
    format!("{:.2} MB", (bytes as f64) / 1_000_000.0)
}

fn median(mut vals: Vec<f64>) -> f64 {
    vals.sort_by(|a, b| a.total_cmp(b));
    let n = vals.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        vals[n / 2]
    } else {
        (vals[n / 2 - 1] + vals[n / 2]) * 0.5
    }
}

fn parse_peak_mb(output: &str) -> u64 {
    let mut max_mb = 0u64;
    let tokens: Vec<&str> = output.split_whitespace().collect();
    for w in tokens.windows(2) {
        if w[1].starts_with("peak") {
            if let Some(num) = w[0].strip_suffix("MB") {
                if let Ok(v) = num.parse::<u64>() {
                    if v > max_mb {
                        max_mb = v;
                    }
                }
            }
        }
    }
    max_mb
}

fn build_path_env(repo_root: &Path) -> String {
    let ninja_dir = repo_root.join("skia-baseline/third_party/ninja");
    let cargo_bin = env::var("HOME")
        .map(|h| PathBuf::from(h).join(".cargo/bin"))
        .unwrap_or_else(|_| PathBuf::from("/usr/local/bin"));
    let orig = env::var("PATH").unwrap_or_default();
    format!("{}:{}:{}", ninja_dir.display(), cargo_bin.display(), orig)
}

fn run_capture(cmd: &mut Command) -> Result<(f64, String), String> {
    let t0 = Instant::now();
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to spawn {:?}: {e}", cmd.get_program()))?;
    let dt = t0.elapsed().as_secs_f64();
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        let tail = combined
            .lines()
            .rev()
            .take(30)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!(
            "Command {:?} failed with {}:\n{tail}",
            cmd.get_program(),
            out.status
        ));
    }
    Ok((dt, combined))
}

fn run_quiet(cmd: &mut Command) -> Result<f64, String> {
    let t0 = Instant::now();
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to spawn {:?}: {e}", cmd.get_program()))?;
    let dt = t0.elapsed().as_secs_f64();
    if !out.status.success() {
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let tail = combined
            .lines()
            .rev()
            .take(30)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!(
            "Command {:?} failed with {}:\n{tail}",
            cmd.get_program(),
            out.status
        ));
    }
    Ok(dt)
}

fn cooldown(secs: u64) {
    if secs > 0 {
        eprintln!("[bench_ab] Cooling down {secs}s...");
        thread::sleep(Duration::from_secs(secs));
    }
}

fn touch_file(path: &Path) -> Result<(), String> {
    let f = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    f.set_modified(SystemTime::now())
        .map_err(|e| format!("set_modified {}: {e}", path.display()))
}

/// Creates a symlinked mirror of `src_dir` inside `dst_dir` (excluding `out/`).
/// If `copy_rel` is provided, only that file is copied so touching it never alters mtimes in `src_dir`.
fn setup_isolated_tree(
    src_dir: &Path,
    dst_dir: &Path,
    copy_rel: Option<&Path>,
) -> Result<(), String> {
    if dst_dir.exists() {
        fs::remove_dir_all(dst_dir).map_err(|e| format!("remove {}: {e}", dst_dir.display()))?;
    }
    fs::create_dir_all(dst_dir).map_err(|e| format!("create_dir {}: {e}", dst_dir.display()))?;
    mirror_dir(src_dir, dst_dir, copy_rel, true)
}

fn mirror_dir(
    src_dir: &Path,
    dst_dir: &Path,
    copy_rel: Option<&Path>,
    skip_out: bool,
) -> Result<(), String> {
    let mut components = copy_rel.map(|p| p.components());
    let next_comp = components
        .as_mut()
        .and_then(|it| it.next())
        .map(|c| c.as_os_str().to_os_string());
    let rest_rel: Option<PathBuf> = components.and_then(|it| {
        let p: PathBuf = it.collect();
        if p.as_os_str().is_empty() {
            None
        } else {
            Some(p)
        }
    });

    for entry in fs::read_dir(src_dir).map_err(|e| format!("read_dir {}: {e}", src_dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry: {e}"))?;
        let name = entry.file_name();
        if skip_out && name == "out" {
            continue;
        }
        let s = entry.path();
        let d = dst_dir.join(&name);

        if next_comp.as_deref() == Some(name.as_os_str()) {
            if let Some(ref rest) = rest_rel {
                fs::create_dir_all(&d).map_err(|e| format!("mkdir {}: {e}", d.display()))?;
                mirror_dir(&s, &d, Some(rest.as_path()), false)?;
            } else {
                fs::copy(&s, &d)
                    .map_err(|e| format!("copy {} -> {}: {e}", s.display(), d.display()))?;
            }
        } else {
            symlink(&s, &d)
                .map_err(|e| format!("symlink {} -> {}: {e}", s.display(), d.display()))?;
        }
    }
    Ok(())
}

/// RAII guard for a temporary detached `git worktree` in `/tmp` so historical tags
/// can be benchmarked without ever modifying `main` or rewriting history.
struct TempWorktree {
    repo_root: PathBuf,
    path: PathBuf,
}

impl TempWorktree {
    fn create(repo_root: &Path, tmp_root: &Path, tag: &str) -> Result<Self, String> {
        let safe_name: String = tag
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let path = tmp_root.join(format!("wt-{safe_name}"));
        if path.exists() {
            let _ = Command::new("git")
                .current_dir(repo_root)
                .args(["worktree", "remove", "--force"])
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = fs::remove_dir_all(&path);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        run_quiet(
            Command::new("git")
                .current_dir(repo_root)
                .args(["worktree", "add", "--detach"])
                .arg(&path)
                .arg(tag),
        )?;

        // Populate git-ignored read-only external symlinks inside the worktree's
        // `skia-baseline/` (and `skia-rewrite/` if missing) pointing at the real
        // read-only `repo_root/skia-baseline/` externals.
        let real_base = repo_root.join("skia-baseline");
        let wt_base = path.join("skia-baseline");
        let wt_rew = path.join("skia-rewrite");
        for rel in EXTERNAL_SYMLINK_PATHS {
            let target = real_base.join(rel);
            if !target.exists() {
                continue;
            }
            for root in [&wt_base, &wt_rew] {
                let link_path = root.join(rel);
                // `exists()` follows symlinks, so it returns false for missing OR broken symlinks.
                if !link_path.exists() {
                    if link_path.symlink_metadata().is_ok() {
                        let _ = fs::remove_file(&link_path);
                    }
                    if let Some(p) = link_path.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    symlink(&target, &link_path).map_err(|e| {
                        format!(
                            "symlink {} -> {}: {e}",
                            target.display(),
                            link_path.display()
                        )
                    })?;
                }
            }
        }

        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            path,
        })
    }
}

impl Drop for TempWorktree {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .current_dir(&self.repo_root)
            .args(["worktree", "remove", "--force"])
            .arg(&self.path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Debug)]
struct CleanBuildResult {
    label: String,
    gn_s: f64,
    /// True parallel `ninja <target>` wall time (Cargo + C++ overlapped naturally by Ninja).
    ninja_s: f64,
    /// Optional standalone clean `cargo build --release --package skia-rs-ffi` wall time.
    standalone_rust_s: Option<f64>,
    libskia_bytes: u64,
    ffi_bytes: u64,
    incr_cpp_s: Option<f64>,
}

impl CleanBuildResult {
    fn total_s(&self) -> f64 {
        self.gn_s + self.ninja_s
    }

    fn total_archive_bytes(&self) -> u64 {
        self.libskia_bytes + self.ffi_bytes
    }
}

fn measure_standalone_rust(cfg: &Config, src_dir: &Path, tag: &str) -> Result<f64, String> {
    let manifest = src_dir.join("rust/Cargo.toml");
    if !manifest.exists() {
        return Ok(0.0);
    }
    let cargo_target = cfg.tmp_root.join(format!("cargo-only-{tag}"));
    if cargo_target.exists() {
        let _ = fs::remove_dir_all(&cargo_target);
    }
    let path_env = build_path_env(&cfg.repo_root);
    let dt = run_quiet(
        Command::new("cargo")
            .env("PATH", path_env)
            .args(["build", "--release", "--manifest-path"])
            .arg(&manifest)
            .arg("--target-dir")
            .arg(&cargo_target)
            .args(["--package", "skia-rs-ffi"]),
    )?;
    let _ = fs::remove_dir_all(&cargo_target);
    Ok(dt)
}

fn run_clean_build(
    cfg: &Config,
    src_dir: &Path,
    label: &str,
    tag_slug: &str,
    target: &str,
    is_rust: bool,
    incr_cpp_rel: Option<&Path>,
) -> Result<CleanBuildResult, String> {
    let tmp_dir = cfg.tmp_root.join(format!("clean-{tag_slug}"));
    setup_isolated_tree(src_dir, &tmp_dir, incr_cpp_rel)?;

    let path_env = build_path_env(&cfg.repo_root);
    let gn_arg = format!("--args={}", cfg.gn_args);
    eprintln!(
        "[bench_ab] Building [{profile}] {label} ({target})...",
        profile = cfg.profile.label()
    );

    let gn_s = run_quiet(
        Command::new("./bin/gn")
            .current_dir(&tmp_dir)
            .env("PATH", &path_env)
            .args(["gen", "out/Bench", &gn_arg]),
    )?;

    // Single real `ninja` invocation so Cargo and C++ compile in parallel naturally.
    let ninja_s = run_quiet(
        Command::new("./third_party/ninja/ninja")
            .current_dir(&tmp_dir)
            .env("PATH", &path_env)
            .args(["-C", "out/Bench", target]),
    )?;

    let out_dir = tmp_dir.join("out/Bench");
    let libskia_bytes = fs::metadata(out_dir.join("libskia.a"))
        .map(|m| m.len())
        .unwrap_or(0);
    let ffi_bytes = if is_rust {
        fs::metadata(out_dir.join("libskia_rs_ffi.a"))
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };

    let incr_cpp_s = if let Some(rel) = incr_cpp_rel {
        touch_file(&tmp_dir.join(rel))?;
        Some(run_quiet(
            Command::new("./third_party/ninja/ninja")
                .current_dir(&tmp_dir)
                .env("PATH", &path_env)
                .args(["-C", "out/Bench", target]),
        )?)
    } else {
        None
    };

    let _ = fs::remove_dir_all(&tmp_dir);

    let standalone_rust_s = if is_rust && cfg.standalone_rust {
        cooldown(cfg.cooldown_secs.min(5));
        eprintln!("[bench_ab] Measuring standalone clean Rust workspace ({label})...");
        Some(measure_standalone_rust(cfg, src_dir, tag_slug)?)
    } else {
        None
    };

    eprintln!(
        "[bench_ab] Done {label}: total={:.2}s (gn={:.2}s, ninja={:.2}s{}) archive={}",
        gn_s + ninja_s,
        gn_s,
        ninja_s,
        standalone_rust_s
            .map(|s| format!(", standalone_rust={s:.2}s"))
            .unwrap_or_default(),
        format_mb(libskia_bytes + ffi_bytes)
    );

    Ok(CleanBuildResult {
        label: label.to_string(),
        gn_s,
        ninja_s,
        standalone_rust_s,
        libskia_bytes,
        ffi_bytes,
        incr_cpp_s,
    })
}

/// Parses GN `key = value` pairs from either a single-line `--args=...` string or an `args.gn` file.
fn parse_gn_args(input: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut cleaned = String::new();
    for line in input.lines() {
        let no_comment = line.split('#').next().unwrap_or("");
        cleaned.push_str(no_comment);
        cleaned.push(' ');
    }
    // Normalize `key = val` -> `key=val` so whitespace-splitting yields `key=val` tokens.
    let mut normalized = String::with_capacity(cleaned.len());
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '=' {
            while normalized.ends_with(' ') || normalized.ends_with('\t') {
                normalized.pop();
            }
            normalized.push('=');
            i += 1;
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
        } else {
            normalized.push(chars[i]);
            i += 1;
        }
    }
    for tok in normalized.split_whitespace() {
        if let Some((k, v)) = tok.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty() && !v.is_empty() {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map
}

fn out_dir_matches_profile(out_dir: &Path, expected_gn_args: &str, is_rust: bool) -> bool {
    let args_path = out_dir.join("args.gn");
    let dm_path = out_dir.join("dm");
    let lib_path = out_dir.join("libskia.a");
    if !args_path.exists() || !dm_path.exists() || !lib_path.exists() {
        return false;
    }
    if is_rust && !out_dir.join("libskia_rs_ffi.a").exists() {
        return false;
    }
    let Ok(contents) = fs::read_to_string(&args_path) else {
        return false;
    };
    parse_gn_args(&contents) == parse_gn_args(expected_gn_args)
}

struct MatchedOutDirs {
    base_out: PathBuf,
    rust_out: PathBuf,
}

/// Ensures both Baseline and Rust `dm` + `libskia.a` directories match `cfg.gn_args`.
/// Reuses existing `out/Original` or `out/Rust` when their `args.gn` matches exactly;
/// otherwise builds a matching `dm` once inside `cfg.tmp_root` (never writing to `skia-baseline/`).
fn ensure_matched_dm_outs(cfg: &Config) -> Result<MatchedOutDirs, String> {
    let path_env = build_path_env(&cfg.repo_root);
    let gn_arg = format!("--args={}", cfg.gn_args);

    let orig_base_out = cfg.repo_root.join("skia-baseline/out/Original");
    let base_out = if out_dir_matches_profile(&orig_base_out, &cfg.gn_args, false) {
        eprintln!(
            "[bench_ab] Reusing matched Baseline [{}]: {}",
            cfg.profile.label(),
            orig_base_out.display()
        );
        orig_base_out
    } else {
        let tmp_tree = cfg
            .tmp_root
            .join(format!("matched-{}-base", cfg.profile.label()));
        eprintln!(
            "[bench_ab] Building matched Baseline dm [{}] in {} (skia-baseline/ untouched)...",
            cfg.profile.label(),
            tmp_tree.display()
        );
        setup_isolated_tree(&cfg.repo_root.join("skia-baseline"), &tmp_tree, None)?;
        run_quiet(
            Command::new("./bin/gn")
                .current_dir(&tmp_tree)
                .env("PATH", &path_env)
                .args(["gen", "out/Bench", &gn_arg]),
        )?;
        run_quiet(
            Command::new("./third_party/ninja/ninja")
                .current_dir(&tmp_tree)
                .env("PATH", &path_env)
                .args(["-C", "out/Bench", "dm"]),
        )?;
        tmp_tree.join("out/Bench")
    };

    let orig_rust_out = cfg.repo_root.join("skia-rewrite/out/Rust");
    let rust_out = if out_dir_matches_profile(&orig_rust_out, &cfg.gn_args, true) {
        eprintln!(
            "[bench_ab] Reusing matched Rust [{}]: {}",
            cfg.profile.label(),
            orig_rust_out.display()
        );
        orig_rust_out
    } else {
        let tmp_tree = cfg
            .tmp_root
            .join(format!("matched-{}-rust", cfg.profile.label()));
        eprintln!(
            "[bench_ab] Building matched Rust dm [{}] in {}...",
            cfg.profile.label(),
            tmp_tree.display()
        );
        setup_isolated_tree(&cfg.repo_root.join("skia-rewrite"), &tmp_tree, None)?;
        run_quiet(
            Command::new("./bin/gn")
                .current_dir(&tmp_tree)
                .env("PATH", &path_env)
                .args(["gen", "out/Bench", &gn_arg]),
        )?;
        run_quiet(
            Command::new("./third_party/ninja/ninja")
                .current_dir(&tmp_tree)
                .env("PATH", &path_env)
                .args(["-C", "out/Bench", "dm"]),
        )?;
        tmp_tree.join("out/Bench")
    };

    Ok(MatchedOutDirs { base_out, rust_out })
}

fn bench_sizes(cfg: &Config, matched: &MatchedOutDirs) -> Result<(), String> {
    let base_out = &matched.base_out;
    let rust_out = &matched.rust_out;
    let sizes_tmp = cfg.tmp_root.join("sizes");
    let _ = fs::remove_dir_all(&sizes_tmp);
    fs::create_dir_all(&sizes_tmp).map_err(|e| format!("mkdir {}: {e}", sizes_tmp.display()))?;

    let base_dm_src = base_out.join("dm");
    let rust_dm_src = rust_out.join("dm");
    let base_dm_copy = sizes_tmp.join("dm-base");
    let rust_dm_copy = sizes_tmp.join("dm-rust");
    fs::copy(&base_dm_src, &base_dm_copy)
        .map_err(|e| format!("copy {}: {e}", base_dm_src.display()))?;
    fs::copy(&rust_dm_src, &rust_dm_copy)
        .map_err(|e| format!("copy {}: {e}", rust_dm_src.display()))?;

    let base_unstripped = fs::metadata(&base_dm_copy).map_err(|e| e.to_string())?.len();
    let rust_unstripped = fs::metadata(&rust_dm_copy).map_err(|e| e.to_string())?.len();
    run_quiet(Command::new("strip").arg(&base_dm_copy).arg(&rust_dm_copy))?;
    let base_stripped = fs::metadata(&base_dm_copy).map_err(|e| e.to_string())?.len();
    let rust_stripped = fs::metadata(&rust_dm_copy).map_err(|e| e.to_string())?.len();

    let base_libskia = fs::metadata(base_out.join("libskia.a"))
        .map_err(|e| e.to_string())?
        .len();
    let rust_libskia = fs::metadata(rust_out.join("libskia.a"))
        .map_err(|e| e.to_string())?
        .len();
    let ffi_a = fs::metadata(rust_out.join("libskia_rs_ffi.a"))
        .map_err(|e| e.to_string())?
        .len();
    let rust_total_lib = rust_libskia + ffi_a;

    let _ = fs::remove_dir_all(&sizes_tmp);

    println!("\n### Binary & Archive Size [profile: {}]\n", cfg.profile.label());
    println!("| Artifact | Baseline C++ | Rust Rewrite | Delta |");
    println!("|---|---:|---:|---:|");
    println!(
        "| `dm` (unstripped) | {} | {} | {} |",
        format_mb(base_unstripped),
        format_mb(rust_unstripped),
        format_delta(base_unstripped as f64, rust_unstripped as f64)
    );
    println!(
        "| `dm` (stripped) | {} | {} | {} |",
        format_mb(base_stripped),
        format_mb(rust_stripped),
        format_delta(base_stripped as f64, rust_stripped as f64)
    );
    println!(
        "| `libskia.a` (+ `libskia_rs_ffi.a`) | {} | {} ({} + {}) | {} |",
        format_mb(base_libskia),
        format_mb(rust_total_lib),
        format_mb(rust_libskia),
        format_mb(ffi_a),
        format_delta(base_libskia as f64, rust_total_lib as f64)
    );

    let mut base_mod_total = 0u64;
    let mut rust_mod_total = 0u64;
    let mut mod_count = 0usize;
    for name in PHASE5_MODULE_ARCHIVES {
        if let Ok(bm) = fs::metadata(base_out.join(name)) {
            base_mod_total += bm.len();
            if let Ok(rm) = fs::metadata(rust_out.join(name)) {
                rust_mod_total += rm.len();
            }
            mod_count += 1;
        }
    }
    if mod_count == PHASE5_MODULE_ARCHIVES.len() {
        let base_combined = base_libskia + base_mod_total;
        let rust_combined = rust_total_lib + rust_mod_total;
        println!(
            "| Phase 5 module archives ({mod_count} `lib*.a`) | {} | {} | {} |",
            format_mb(base_mod_total),
            format_mb(rust_mod_total),
            format_delta(base_mod_total as f64, rust_mod_total as f64)
        );
        println!(
            "| `libskia.a` + all Phase 5 modules (+ `libskia_rs_ffi.a`) | {} | {} | {} |",
            format_mb(base_combined),
            format_mb(rust_combined),
            format_delta(base_combined as f64, rust_combined as f64)
        );
    }
    Ok(())
}

fn run_dm_sharded_with_env(
    dm_bin: &Path,
    res_path: &Path,
    base_args: &[&str],
    shards: usize,
    extra_env: &[(&str, &str)],
    unset_env: &[&str],
) -> Result<(f64, u64, f64), String> {
    let t0 = Instant::now();
    let results: Result<Vec<(f64, u64)>, String> = thread::scope(|s| {
        let mut handles = Vec::with_capacity(shards);
        for i in 0..shards {
            handles.push(s.spawn(move || -> Result<(f64, u64), String> {
                let mut cmd = Command::new(dm_bin);
                cmd.current_dir("/tmp")
                    .arg("--resourcePath")
                    .arg(res_path)
                    .args(base_args)
                    .args(["--shard", &i.to_string(), "--shards", &shards.to_string()]);
                for k in unset_env {
                    cmd.env_remove(k);
                }
                for (k, v) in extra_env {
                    cmd.env(k, v);
                }
                let (dt, out) = run_capture(&mut cmd)?;
                Ok((dt, parse_peak_mb(&out)))
            }));
        }
        let mut out = Vec::with_capacity(shards);
        for h in handles {
            out.push(h.join().map_err(|_| "shard thread panicked".to_string())??);
        }
        Ok(out)
    });
    let shard_res = results?;
    let wall = t0.elapsed().as_secs_f64();
    let max_peak = shard_res.iter().map(|(_, p)| *p).max().unwrap_or(0);
    let sum_wall = shard_res.iter().map(|(d, _)| *d).sum::<f64>();
    Ok((wall, max_peak, sum_wall))
}

fn run_dm_sharded(
    dm_bin: &Path,
    res_path: &Path,
    base_args: &[&str],
    shards: usize,
) -> Result<(f64, u64, f64), String> {
    run_dm_sharded_with_env(dm_bin, res_path, base_args, shards, GPU_ENV, &[])
}

struct HwGpuEnv {
    backend_desc: String,
    vars: Vec<(String, String)>,
    unset: Vec<&'static str>,
    has_hw_vulkan: bool,
    vulkan_note: Option<String>,
}

fn find_hw_vulkan_icd(icd_dir: &Path, is_wsl_d3d12: bool) -> Option<PathBuf> {
    let entries = fs::read_dir(icd_dir).ok()?;
    let mut candidates: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".json") || name.starts_with("lvp_icd") {
            continue;
        }
        if is_wsl_d3d12 {
            // On WSL2 (/dev/dxg), only Mesa Dozen (dzn_icd*.json) provides hardware Vulkan over D3D12.
            if name.starts_with("dzn_icd") {
                candidates.push(path);
            }
        } else {
            candidates.push(path);
        }
    }
    candidates.sort();
    candidates.into_iter().next()
}

fn query_nvidia_gpu_desc() -> Option<String> {
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=name,driver_version", "--format=csv,noheader"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

fn detect_hw_gpu_env(adapter: Option<&str>) -> Result<HwGpuEnv, String> {
    let is_wsl_d3d12 = Path::new("/dev/dxg").exists()
        && Path::new("/usr/lib/wsl/lib").exists()
        && (Path::new("/usr/lib/x86_64-linux-gnu/dri/d3d12_dri.so").exists()
            || Path::new("/usr/lib/dri/d3d12_dri.so").exists());

    let mut vars: Vec<(String, String)> = vec![
        ("EGL_PLATFORM".into(), "surfaceless".into()),
        ("LIBGL_ALWAYS_SOFTWARE".into(), "0".into()),
        // Disable on-disk GPU shader caches so Baseline and Rust compile shaders symmetrically.
        ("MESA_SHADER_CACHE_DISABLE".into(), "true".into()),
        ("__GL_SHADER_DISK_CACHE".into(), "0".into()),
    ];
    let unset: Vec<&'static str> = vec!["LP_NUM_THREADS", "VK_ICD_FILENAMES"];
    let icd_dir = Path::new("/usr/share/vulkan/icd.d");

    if is_wsl_d3d12 {
        vars.push(("GALLIUM_DRIVER".into(), "d3d12".into()));
        let ld_path = match env::var("LD_LIBRARY_PATH") {
            Ok(existing) if !existing.is_empty() => format!("/usr/lib/wsl/lib:{existing}"),
            _ => "/usr/lib/wsl/lib".to_string(),
        };
        vars.push(("LD_LIBRARY_PATH".into(), ld_path));
        if let Some(name) = adapter {
            vars.push(("MESA_D3D12_DEFAULT_ADAPTER_NAME".into(), name.to_string()));
        }
        let dzn_icd = find_hw_vulkan_icd(icd_dir, true);
        let has_hw_vulkan = if let Some(ref icd) = dzn_icd {
            vars.push(("VK_ICD_FILENAMES".into(), icd.display().to_string()));
            true
        } else {
            false
        };
        let gpu_label = match (adapter, query_nvidia_gpu_desc()) {
            (Some(a), Some(nv)) if a.eq_ignore_ascii_case("nvidia") => {
                format!("WSL2 Mesa D3D12 ({nv})")
            }
            (Some(a), _) => format!("WSL2 Mesa D3D12 (adapter filter: {a})"),
            (None, Some(nv)) => format!("WSL2 Mesa D3D12 (default adapter; host GPU: {nv})"),
            (None, None) => "WSL2 Mesa D3D12 (default adapter)".to_string(),
        };
        let vulkan_note = if has_hw_vulkan {
            None
        } else {
            Some(
                "Hardware Vulkan (`vk`/`grvk`) skipped on WSL2: no Mesa Dozen (`dzn_icd*.json`) ICD found in `/usr/share/vulkan/icd.d/`; OpenGL (`gl`/`gles`) ran on real hardware via Mesa D3D12."
                    .to_string(),
            )
        };
        return Ok(HwGpuEnv {
            backend_desc: gpu_label,
            vars,
            unset,
            has_hw_vulkan,
            vulkan_note,
        });
    }

    if Path::new("/dev/dri/renderD128").exists() {
        let hw_vk = find_hw_vulkan_icd(icd_dir, false);
        let has_hw_vulkan = hw_vk.is_some();
        let gpu_label = query_nvidia_gpu_desc()
            .map(|nv| format!("Native Linux GPU ({nv})"))
            .unwrap_or_else(|| "Native Linux DRI GPU (/dev/dri/renderD128)".to_string());
        let vulkan_note = if has_hw_vulkan {
            None
        } else {
            Some(
                "Hardware Vulkan (`vk`/`grvk`) skipped: no hardware Vulkan ICD found in `/usr/share/vulkan/icd.d/`."
                    .to_string(),
            )
        };
        return Ok(HwGpuEnv {
            backend_desc: gpu_label,
            vars,
            unset,
            has_hw_vulkan,
            vulkan_note,
        });
    }

    Err(
        "No hardware GPU detected (neither WSL2 /dev/dxg + d3d12_dri.so nor native /dev/dri/renderD128)."
            .to_string(),
    )
}

fn bench_hw_gpu(cfg: &Config, matched: &MatchedOutDirs) -> Result<(), String> {
    if !matches!(cfg.profile, Profile::Ganesh | Profile::Full | Profile::FullDawn) {
        return Err(
            "--hw-gpu requires a GPU-enabled profile (--profile ganesh, --profile full, or --profile full-dawn)."
                .to_string(),
        );
    }
    let hw = detect_hw_gpu_env(cfg.gpu_adapter.as_deref())?;
    let base_dm = matched.base_out.join("dm");
    let rust_dm = matched.rust_out.join("dm");
    let res_path = cfg.repo_root.join("skia-rewrite/resources");
    let env_refs: Vec<(&str, &str)> = hw
        .vars
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    println!(
        "\n### Hardware GPU Execution Time & Peak Memory [profile: {}]\n\n- **Hardware Driver:** {}\n- **Shader Cache:** Disabled (`MESA_SHADER_CACHE_DISABLE=true`, `__GL_SHADER_DISK_CACHE=0`) for symmetric cold-cache A/B fairness.\n",
        cfg.profile.label(),
        hw.backend_desc
    );
    println!("| Workload | Baseline C++ | Rust Rewrite | Delta |");
    println!("|---|---:|---:|---:|");

    let mut gpu_cfgs: Vec<&str> = vec!["gl", "gles"];
    if hw.has_hw_vulkan {
        gpu_cfgs.insert(0, "vk");
    }

    for gpu_cfg in gpu_cfgs {
        eprintln!(
            "[bench_ab] Running hardware GPU `--config {gpu_cfg}` ({})...",
            hw.backend_desc
        );
        let mut args = vec!["--src", "gm", "--config", gpu_cfg, "--nographite", "--match"];
        args.extend_from_slice(EXCLUDES_GANESH);

        let mut b_cmd = Command::new(&base_dm);
        b_cmd
            .current_dir("/tmp")
            .arg("--resourcePath")
            .arg(&res_path)
            .args(&args);
        let mut r_cmd = Command::new(&rust_dm);
        r_cmd
            .current_dir("/tmp")
            .arg("--resourcePath")
            .arg(&res_path)
            .args(&args);
        for k in &hw.unset {
            b_cmd.env_remove(k);
            r_cmd.env_remove(k);
        }
        for (k, v) in &env_refs {
            b_cmd.env(k, v);
            r_cmd.env(k, v);
        }

        let (bt, bo) = run_capture(&mut b_cmd)?;
        let (rt, ro) = run_capture(&mut r_cmd)?;
        let bp = parse_peak_mb(&bo);
        let rp = parse_peak_mb(&ro);
        println!(
            "| `--src gm --config {gpu_cfg}` [HW GPU] (wall, 1 run) | `{bt:.2}s` | `{rt:.2}s` | `{}` |",
            format_delta(bt, rt)
        );
        println!(
            "| `--src gm --config {gpu_cfg}` [HW GPU] (peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
            format_delta(bp as f64, rp as f64)
        );
    }

    if hw.has_hw_vulkan && matches!(cfg.profile, Profile::Full | Profile::FullDawn) {
        let mut grvk_args = vec!["--src", "gm", "--config", "grvk", "--match"];
        grvk_args.extend_from_slice(EXCLUDES_GRAPHITE);
        let (bw, bp, bs) =
            run_dm_sharded_with_env(&base_dm, &res_path, &grvk_args, 6, &env_refs, &hw.unset)?;
        let (rw, rp, rs) =
            run_dm_sharded_with_env(&rust_dm, &res_path, &grvk_args, 6, &env_refs, &hw.unset)?;
        println!(
            "| `--src gm --config grvk` [HW GPU] (6 shards, wall) | `{bw:.2}s` *(sum `{bs:.2}s`)* | `{rw:.2}s` *(sum `{rs:.2}s`)* | `{}` |",
            format_delta(bw, rw)
        );
        println!(
            "| `--src gm --config grvk` [HW GPU] (max shard peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
            format_delta(bp as f64, rp as f64)
        );
    }

    if let Some(note) = hw.vulkan_note {
        println!("\n> **Note:** {note}");
    }

    Ok(())
}

fn bench_exec(cfg: &Config, matched: &MatchedOutDirs) -> Result<(), String> {
    let base_dm = matched.base_out.join("dm");
    let rust_dm = matched.rust_out.join("dm");
    let res_path = cfg.repo_root.join("skia-rewrite/resources");

    println!(
        "\n### Execution Time & Peak Memory [profile: {}] (Median of {} Runs)\n",
        cfg.profile.label(),
        cfg.runs
    );
    println!("| Workload | Baseline C++ | Rust Rewrite | Delta |");
    println!("|---|---:|---:|---:|");

    let mut cpu_gm_args: Vec<&str> = vec!["--src", "gm", "--nogpu", "--nographite", "--config", "8888", "--match"];
    cpu_gm_args.extend_from_slice(EXCLUDES_CPU);
    let cpu_test_args: Vec<&str> = vec!["--src", "tests", "--nogpu", "--nographite", "--config", "8888"];

    for (label, extra_args) in [
        ("--src gm --nogpu --nographite --config 8888", cpu_gm_args),
        ("--src tests --nogpu --nographite --config 8888", cpu_test_args),
    ] {
        let mut b_times = Vec::with_capacity(cfg.runs);
        let mut r_times = Vec::with_capacity(cfg.runs);
        let mut b_peak = 0u64;
        let mut r_peak = 0u64;

        for _ in 0..cfg.runs {
            let (dt, out) = run_capture(
                Command::new(&base_dm)
                    .current_dir("/tmp")
                    .arg("--resourcePath")
                    .arg(&res_path)
                    .args(&extra_args),
            )?;
            b_times.push(dt);
            b_peak = b_peak.max(parse_peak_mb(&out));

            let (dt, out) = run_capture(
                Command::new(&rust_dm)
                    .current_dir("/tmp")
                    .arg("--resourcePath")
                    .arg(&res_path)
                    .args(&extra_args),
            )?;
            r_times.push(dt);
            r_peak = r_peak.max(parse_peak_mb(&out));
        }

        let b_med = median(b_times);
        let r_med = median(r_times);
        println!(
            "| `{label}` (wall) | `{b_med:.2}s` | `{r_med:.2}s` | `{}` |",
            format_delta(b_med, r_med)
        );
        println!(
            "| `{label}` (peak RSS) | `{b_peak} MB` | `{r_peak} MB` | `{}` |",
            format_delta(b_peak as f64, r_peak as f64)
        );
    }

    if matches!(cfg.profile, Profile::Ganesh | Profile::Full | Profile::FullDawn) {
        for gpu_cfg in ["vk", "gl", "gles"] {
            let mut args = vec!["--src", "gm", "--config", gpu_cfg, "--nographite", "--match"];
            args.extend_from_slice(EXCLUDES_GANESH);
            let mut b_cmd = Command::new(&base_dm);
            b_cmd.current_dir("/tmp").arg("--resourcePath").arg(&res_path).args(&args);
            let mut r_cmd = Command::new(&rust_dm);
            r_cmd.current_dir("/tmp").arg("--resourcePath").arg(&res_path).args(&args);
            for (k, v) in GPU_ENV {
                b_cmd.env(k, v);
                r_cmd.env(k, v);
            }
            let (bt, bo) = run_capture(&mut b_cmd)?;
            let (rt, ro) = run_capture(&mut r_cmd)?;
            let bp = parse_peak_mb(&bo);
            let rp = parse_peak_mb(&ro);
            println!(
                "| `--src gm --config {gpu_cfg}` (wall, 1 run) | `{bt:.2}s` | `{rt:.2}s` | `{}` |",
                format_delta(bt, rt)
            );
            println!(
                "| `--src gm --config {gpu_cfg}` (peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
                format_delta(bp as f64, rp as f64)
            );
        }

        // Ganesh Mock (3-run median)
        let mut mock_args = vec!["--src", "gm", "--config", "mock", "--nographite", "--match"];
        mock_args.extend_from_slice(EXCLUDES_GANESH);
        let mut b_times = Vec::with_capacity(cfg.runs);
        let mut r_times = Vec::with_capacity(cfg.runs);
        let mut b_peak = 0u64;
        let mut r_peak = 0u64;
        for _ in 0..cfg.runs {
            let mut b_cmd = Command::new(&base_dm);
            b_cmd.current_dir("/tmp").arg("--resourcePath").arg(&res_path).args(&mock_args);
            let mut r_cmd = Command::new(&rust_dm);
            r_cmd.current_dir("/tmp").arg("--resourcePath").arg(&res_path).args(&mock_args);
            for (k, v) in GPU_ENV {
                b_cmd.env(k, v);
                r_cmd.env(k, v);
            }
            let (bt, bo) = run_capture(&mut b_cmd)?;
            let (rt, ro) = run_capture(&mut r_cmd)?;
            b_times.push(bt);
            r_times.push(rt);
            b_peak = b_peak.max(parse_peak_mb(&bo));
            r_peak = r_peak.max(parse_peak_mb(&ro));
        }
        let bm = median(b_times);
        let rm = median(r_times);
        println!(
            "| `--src gm --config mock` (wall, median) | `{bm:.2}s` | `{rm:.2}s` | `{}` |",
            format_delta(bm, rm)
        );
        println!(
            "| `--src gm --config mock` (peak RSS) | `{b_peak} MB` | `{r_peak} MB` | `{}` |",
            format_delta(b_peak as f64, r_peak as f64)
        );
    }

    if matches!(cfg.profile, Profile::Full | Profile::FullDawn) {
        let mut grvk_args = vec!["--src", "gm", "--config", "grvk", "--match"];
        grvk_args.extend_from_slice(EXCLUDES_GRAPHITE);
        let (bw, bp, bs) = run_dm_sharded(&base_dm, &res_path, &grvk_args, 6)?;
        let (rw, rp, rs) = run_dm_sharded(&rust_dm, &res_path, &grvk_args, 6)?;
        println!(
            "| `--src gm --config grvk` (6 shards, wall) | `{bw:.2}s` *(sum `{bs:.2}s`)* | `{rw:.2}s` *(sum `{rs:.2}s`)* | `{}` |",
            format_delta(bw, rw)
        );
        println!(
            "| `--src gm --config grvk` (max shard peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
            format_delta(bp as f64, rp as f64)
        );

        let grtest_args = vec![
            "--src",
            "tests",
            "--nocpu",
            "--nogpu",
            "--match",
            "~PaintParamsKeyTestReduced",
            "~BigImageTest_Graphite",
        ];
        let (bw, bp, bs) = run_dm_sharded(&base_dm, &res_path, &grtest_args, 4)?;
        let (rw, rp, rs) = run_dm_sharded(&rust_dm, &res_path, &grtest_args, 4)?;
        println!(
            "| `--src tests --nocpu --nogpu` (Graphite tests, 4 shards) | `{bw:.2}s` *(sum `{bs:.2}s`)* | `{rw:.2}s` *(sum `{rs:.2}s`)* | `{}` |",
            format_delta(bw, rw)
        );
        println!(
            "| `--src tests --nocpu --nogpu` (max shard peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
            format_delta(bp as f64, rp as f64)
        );

        if cfg.profile == Profile::FullDawn {
            let mut grdawn_args = vec!["--src", "gm", "--config", "grdawn_vk", "--match"];
            grdawn_args.extend_from_slice(EXCLUDES_GRAPHITE);
            let (bw, bp, bs) = run_dm_sharded(&base_dm, &res_path, &grdawn_args, 6)?;
            let (rw, rp, rs) = run_dm_sharded(&rust_dm, &res_path, &grdawn_args, 6)?;
            println!(
                "| `--src gm --config grdawn_vk` (6 shards, wall) | `{bw:.2}s` *(sum `{bs:.2}s`)* | `{rw:.2}s` *(sum `{rs:.2}s`)* | `{}` |",
                format_delta(bw, rw)
            );
            println!(
                "| `--src gm --config grdawn_vk` (max shard peak RSS) | `{bp} MB` | `{rp} MB` | `{}` |",
                format_delta(bp as f64, rp as f64)
            );
        }
    }

    Ok(())
}

fn bench_phase5_exec(cfg: &Config, matched: &MatchedOutDirs) -> Result<(), String> {
    let base_dm = matched.base_out.join("dm");
    let rust_dm = matched.rust_out.join("dm");
    let res_path = cfg.repo_root.join("skia-rewrite/resources");
    let lotties_dir = res_path.join("skottie");
    let svg_fonts_dir = res_path.join("fonts/svg");
    let svg_planets_dir = res_path.join("fonts/svg/planets");

    println!(
        "\n### Phase 5 Execution Time & Peak Memory [profile: {}] (Median of {} Runs)\n",
        cfg.profile.label(),
        cfg.runs
    );
    println!("| Workload | Baseline C++ | Rust Rewrite | Delta |");
    println!("|---|---:|---:|---:|");

    let lottie_args: Vec<String> = vec![
        "--src".into(),
        "lottie".into(),
        "--lotties".into(),
        lotties_dir.display().to_string(),
        "--config".into(),
        "8888".into(),
        "--nogpu".into(),
        "--nographite".into(),
    ];
    let svg_dom_args: Vec<String> = vec![
        "--src".into(),
        "svg".into(),
        "--svgs".into(),
        res_path.display().to_string(),
        svg_fonts_dir.display().to_string(),
        svg_planets_dir.display().to_string(),
        "--config".into(),
        "8888".into(),
        "--nogpu".into(),
        "--nographite".into(),
    ];
    let mut pdf_args: Vec<String> = vec![
        "--src".into(),
        "gm".into(),
        "--config".into(),
        "pdf".into(),
        "--nogpu".into(),
        "--nographite".into(),
        "--match".into(),
    ];
    pdf_args.extend(EXCLUDES_PHASE5_SINK.iter().map(|s| (*s).to_string()));

    let mut svg_write_args: Vec<String> = vec![
        "--threads".into(),
        "0".into(),
        "--src".into(),
        "gm".into(),
        "--config".into(),
        "svg".into(),
        "--nogpu".into(),
        "--nographite".into(),
        "--match".into(),
    ];
    svg_write_args.extend(EXCLUDES_PHASE5_SINK.iter().map(|s| (*s).to_string()));

    let para_args: Vec<String> = vec![
        "--src".into(),
        "tests".into(),
        "--match".into(),
        "Paragraph".into(),
        "--nogpu".into(),
        "--nographite".into(),
    ];

    let workloads: Vec<(&str, Vec<String>, usize)> = vec![
        ("--src lottie --config 8888 (187 Lottie animations)", lottie_args, cfg.runs),
        ("--src svg --config 8888 (14 SVG DOM renders)", svg_dom_args, cfg.runs),
        ("--src gm --config pdf (979 PDF GM streams)", pdf_args, cfg.runs),
        ("--threads 0 --src gm --config svg (979 SVG XML streams)", svg_write_args, cfg.runs),
        ("--src tests --match Paragraph (253 Paragraph tests)", para_args, cfg.runs),
    ];

    for (label, extra_args, n_runs) in workloads {
        let mut b_times = Vec::with_capacity(n_runs);
        let mut r_times = Vec::with_capacity(n_runs);
        let mut b_peak = 0u64;
        let mut r_peak = 0u64;

        for _ in 0..n_runs {
            let (dt, out) = run_capture(
                Command::new(&base_dm)
                    .current_dir("/tmp")
                    .arg("--resourcePath")
                    .arg(&res_path)
                    .args(&extra_args),
            )?;
            b_times.push(dt);
            b_peak = b_peak.max(parse_peak_mb(&out));

            let (dt, out) = run_capture(
                Command::new(&rust_dm)
                    .current_dir("/tmp")
                    .arg("--resourcePath")
                    .arg(&res_path)
                    .args(&extra_args),
            )?;
            r_times.push(dt);
            r_peak = r_peak.max(parse_peak_mb(&out));
        }

        let b_med = median(b_times);
        let r_med = median(r_times);
        println!(
            "| `{label}` (wall) | `{b_med:.2}s` | `{r_med:.2}s` | `{}` |",
            format_delta(b_med, r_med)
        );
        println!(
            "| `{label}` (peak RSS) | `{b_peak} MB` | `{r_peak} MB` | `{}` |",
            format_delta(b_peak as f64, r_peak as f64)
        );
    }

    Ok(())
}

fn bench_compile(cfg: &Config) -> Result<(), String> {
    let base_dir = cfg.repo_root.join("skia-baseline");
    let rust_dir = cfg.repo_root.join("skia-rewrite");

    println!(
        "\n### Compile Time [profile: {}]\n\nGN args: `{}`\n",
        cfg.profile.label(),
        cfg.gn_args
    );
    println!("| Build Measurement | Baseline C++ | Rust Rewrite | Delta |");
    println!("|---|---:|---:|---:|");

    if cfg.run_clean_libskia {
        let b = run_clean_build(cfg, &base_dir, "Baseline C++", "libskia-base", "libskia.a", false, None)?;
        cooldown(cfg.cooldown_secs);
        let r = run_clean_build(cfg, &rust_dir, "Rust Rewrite", "libskia-rust", "libskia.a", true, None)?;
        println!(
            "| Clean `libskia.a` [{}] | `{:.2}s` *(gn {:.2}s + ninja {:.2}s)* | `{:.2}s` *(gn {:.2}s + parallel ninja {:.2}s)* | `{}` |",
            cfg.profile.label(),
            b.total_s(),
            b.gn_s,
            b.ninja_s,
            r.total_s(),
            r.gn_s,
            r.ninja_s,
            format_delta(b.total_s(), r.total_s())
        );
        if let Some(rs) = r.standalone_rust_s {
            println!("| Clean Rust workspace (standalone `cargo build --release`) | — | `{rs:.2}s` | — |");
        }
        println!(
            "| Clean `libskia.a` (+ `libskia_rs_ffi.a`) size [{}] | {} | {} ({} + {}) | `{}` |",
            cfg.profile.label(),
            format_mb(b.libskia_bytes),
            format_mb(r.total_archive_bytes()),
            format_mb(r.libskia_bytes),
            format_mb(r.ffi_bytes),
            format_delta(b.libskia_bytes as f64, r.total_archive_bytes() as f64)
        );
    }

    if cfg.run_clean_dm {
        cooldown(cfg.cooldown_secs);
        let b = run_clean_build(
            cfg,
            &base_dir,
            "Baseline dm",
            "dm-base",
            "dm",
            false,
            Some(Path::new("src/core/SkMathPriv.cpp")),
        )?;
        cooldown(cfg.cooldown_secs);
        let r = run_clean_build(
            cfg,
            &rust_dir,
            "Rust dm",
            "dm-rust",
            "dm",
            true,
            Some(Path::new("src/rust_bridge/SkMath_rust.cpp")),
        )?;
        println!(
            "| Clean full `dm` [{}] | `{:.2}s` *(gn {:.2}s + ninja {:.2}s)* | `{:.2}s` *(gn {:.2}s + parallel ninja {:.2}s)* | `{}` |",
            cfg.profile.label(),
            b.total_s(),
            b.gn_s,
            b.ninja_s,
            r.total_s(),
            r.gn_s,
            r.ninja_s,
            format_delta(b.total_s(), r.total_s())
        );
        if let (Some(bi), Some(ri)) = (b.incr_cpp_s, r.incr_cpp_s) {
            println!(
                "| Incremental `dm` (single `.cpp` touch) | `{bi:.2}s` | `{ri:.2}s` | `{}` |",
                format_delta(bi, ri)
            );
        }
    }

    if cfg.run_incr {
        let path_env = build_path_env(&cfg.repo_root);
        let cpp_path = rust_dir.join("src/rust_bridge/SkMath_rust.cpp");
        let root_rs = rust_dir.join("rust/crates/skia-rs-math/src/lib.rs");
        let leaf_rs = if rust_dir.join("rust/crates/skia-rs-skottie-effects/src/lib.rs").exists() {
            rust_dir.join("rust/crates/skia-rs-skottie-effects/src/lib.rs")
        } else if rust_dir.join("rust/crates/skia-rs-graphite-vk-exec/src/lib.rs").exists() {
            rust_dir.join("rust/crates/skia-rs-graphite-vk-exec/src/lib.rs")
        } else {
            rust_dir.join("rust/crates/skia-rs-canvas/src/lib.rs")
        };

        for (label, p) in [
            ("Incremental `dm` (Rust bridge `.cpp` touch)", cpp_path),
            ("Incremental `dm` (root `.rs` touch)", root_rs),
            ("Incremental `dm` (leaf `.rs` touch)", leaf_rs),
        ] {
            if p.exists() {
                touch_file(&p)?;
                let dt = run_quiet(
                    Command::new("./third_party/ninja/ninja")
                        .current_dir(&rust_dir)
                        .env("PATH", &path_env)
                        .args(["-C", "out/Rust", "dm"]),
                )?;
                println!("| {label} | — | `{dt:.2}s` | — |");
            }
        }
    }

    Ok(())
}

fn bench_sweep_tags(cfg: &Config) -> Result<(), String> {
    let base_dir = cfg.repo_root.join("skia-baseline");
    let mut rows: Vec<CleanBuildResult> = Vec::with_capacity(cfg.sweep_tags.len() + 1);

    let base_res = run_clean_build(
        cfg,
        &base_dir,
        "Baseline C++",
        &format!("sweep-{}-base", cfg.profile.label()),
        "libskia.a",
        false,
        None,
    )?;
    rows.push(base_res.clone());

    for tag in &cfg.sweep_tags {
        cooldown(cfg.cooldown_secs);
        let wt = TempWorktree::create(&cfg.repo_root, &cfg.tmp_root, tag)?;
        let wt_rew = wt.path.join("skia-rewrite");
        let slug = format!(
            "sweep-{}-{}",
            cfg.profile.label(),
            tag.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        );
        let res = run_clean_build(cfg, &wt_rew, tag, &slug, "libskia.a", true, None)?;
        rows.push(res);
        // `wt` drops here and removes the temporary worktree cleanly.
    }

    println!(
        "\n### Cross-Phase Clean `libskia.a` Sweep [profile: {}]\n",
        cfg.profile.label()
    );
    println!("GN args: `{}`\n", cfg.gn_args);
    println!("| Stage / Tag | Clean `libskia.a` (parallel) | vs. Baseline | Standalone Rust (`cargo --release`) | `libskia.a` (+ `libskia_rs_ffi.a`) | Size vs. Baseline |");
    println!("|---|---:|---:|---:|---:|---:|");
    for r in &rows {
        let time_delta = if r.label == "Baseline C++" {
            "—".to_string()
        } else {
            format_delta(base_res.total_s(), r.total_s())
        };
        let rust_col = r
            .standalone_rust_s
            .map(|s| format!("`{s:.2}s`"))
            .unwrap_or_else(|| "—".to_string());
        let size_col = if r.ffi_bytes > 0 {
            format!(
                "`{}` *({} + {})*",
                format_mb(r.total_archive_bytes()),
                format_mb(r.libskia_bytes),
                format_mb(r.ffi_bytes)
            )
        } else {
            format!("`{}`", format_mb(r.libskia_bytes))
        };
        let size_delta = if r.label == "Baseline C++" {
            "—".to_string()
        } else {
            format_delta(
                base_res.libskia_bytes as f64,
                r.total_archive_bytes() as f64,
            )
        };
        println!(
            "| `{}` | `{:.2}s` *(gn {:.2}s + ninja {:.2}s)* | `{time_delta}` | {rust_col} | {size_col} | `{size_delta}` |",
            r.label,
            r.total_s(),
            r.gn_s,
            r.ninja_s
        );
    }

    if let Some(ref json_path) = cfg.json_out {
        let mut entries = Vec::with_capacity(rows.len());
        for r in &rows {
            let rust_json = r
                .standalone_rust_s
                .map(|v| format!("{v:.2}"))
                .unwrap_or_else(|| "null".to_string());
            entries.push(format!(
                "  {{\"label\": \"{}\", \"gn_s\": {:.2}, \"ninja_s\": {:.2}, \"total_s\": {:.2}, \"standalone_rust_s\": {}, \"libskia_bytes\": {}, \"ffi_bytes\": {}, \"total_archive_bytes\": {}}}",
                r.label,
                r.gn_s,
                r.ninja_s,
                r.total_s(),
                rust_json,
                r.libskia_bytes,
                r.ffi_bytes,
                r.total_archive_bytes()
            ));
        }
        let body = format!(
            "{{\n  \"profile\": \"{}\",\n  \"gn_args\": \"{}\",\n  \"rows\": [\n{}\n  ]\n}}\n",
            cfg.profile.label(),
            cfg.gn_args,
            entries.join(",\n")
        );
        fs::write(json_path, body)
            .map_err(|e| format!("write {}: {e}", json_path.display()))?;
    }

    Ok(())
}

fn main() -> ExitCode {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return ExitCode::FAILURE;
        }
    };

    if !cfg.sweep_tags.is_empty() {
        if let Err(e) = bench_sweep_tags(&cfg) {
            eprintln!("ERROR (sweep): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }
    let matched_outs = if cfg.run_sizes || cfg.run_exec || cfg.run_hw_gpu || cfg.run_phase5_exec {
        match ensure_matched_dm_outs(&cfg) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("ERROR (preparing matched profile binaries): {e}");
                let _ = fs::remove_dir_all(&cfg.tmp_root);
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    if cfg.run_sizes {
        if let Err(e) = bench_sizes(&cfg, matched_outs.as_ref().expect("matched outs")) {
            eprintln!("ERROR (sizes): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }
    if cfg.run_exec {
        if let Err(e) = bench_exec(&cfg, matched_outs.as_ref().expect("matched outs")) {
            eprintln!("ERROR (exec): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }
    if cfg.run_hw_gpu {
        if let Err(e) = bench_hw_gpu(&cfg, matched_outs.as_ref().expect("matched outs")) {
            eprintln!("ERROR (hw-gpu): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }
    if cfg.run_phase5_exec {
        if let Err(e) = bench_phase5_exec(&cfg, matched_outs.as_ref().expect("matched outs")) {
            eprintln!("ERROR (phase5-exec): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }
    if cfg.run_clean_libskia || cfg.run_clean_dm || cfg.run_incr {
        if let Err(e) = bench_compile(&cfg) {
            eprintln!("ERROR (compile): {e}");
            let _ = fs::remove_dir_all(&cfg.tmp_root);
            return ExitCode::FAILURE;
        }
    }

    let _ = fs::remove_dir_all(&cfg.tmp_root);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_median_and_delta() {
        assert!((median(vec![8.4, 7.38, 7.40]) - 7.40).abs() < 1e-9);
        assert!((median(vec![1.0, 3.0, 2.0, 4.0]) - 2.5).abs() < 1e-9);
        assert_eq!(format_delta(100.0, 94.1), "-5.9%");
        assert_eq!(format_delta(100.0, 104.6), "+4.6%");
    }

    #[test]
    fn test_parse_peak_mb() {
        let sample = "[3726/3726] 899MB RAM, 1249MB peak, 0 queued, 1 threads:\nFinished!\n";
        assert_eq!(parse_peak_mb(sample), 1249);
    }

    #[test]
    fn test_profiles() {
        assert_eq!(Profile::parse("cpu").unwrap(), Profile::Cpu);
        assert_eq!(Profile::parse("ganesh").unwrap(), Profile::Ganesh);
        assert_eq!(Profile::parse("full").unwrap(), Profile::Full);
        assert_eq!(Profile::parse("gpu").unwrap(), Profile::Full);
        assert_eq!(Profile::parse("full-dawn").unwrap(), Profile::FullDawn);
        assert_eq!(Profile::parse("gpu-dawn").unwrap(), Profile::FullDawn);
        assert!(Profile::parse("invalid").is_err());
        assert!(Profile::Ganesh.default_gn_args().contains("skia_enable_graphite=false"));
        assert!(Profile::Full.default_gn_args().contains("skia_use_dawn=false"));
        assert!(Profile::FullDawn.default_gn_args().contains("skia_use_dawn=true"));
    }

    #[test]
    fn test_parse_gn_args_matching() {
        let args_gn_file = "# comment\nis_debug = false\nskia_use_fontconfig = false\nskia_use_system_freetype2 = false\nskia_use_gl = false\n";
        assert_eq!(parse_gn_args(args_gn_file), parse_gn_args(CPU_GN_ARGS));
        assert_ne!(parse_gn_args(args_gn_file), parse_gn_args(GPU_GN_ARGS));
        assert_ne!(parse_gn_args(GPU_GN_ARGS), parse_gn_args(GPU_DAWN_GN_ARGS));
    }

    #[test]
    fn test_find_hw_vulkan_icd_filters_lavapipe() {
        let dir = env::temp_dir().join("bench-ab-test-icds");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("lvp_icd.x86_64.json"), "{}").unwrap();
        fs::write(dir.join("intel_icd.x86_64.json"), "{}").unwrap();
        // On WSL2 D3D12, native PCI ICDs like intel_icd must be ignored (only dzn_icd works).
        assert!(find_hw_vulkan_icd(&dir, true).is_none());
        // On native Linux, non-lavapipe ICDs are accepted.
        assert_eq!(
            find_hw_vulkan_icd(&dir, false)
                .unwrap()
                .file_name()
                .unwrap(),
            "intel_icd.x86_64.json"
        );
        fs::write(dir.join("dzn_icd.x86_64.json"), "{}").unwrap();
        assert_eq!(
            find_hw_vulkan_icd(&dir, true)
                .unwrap()
                .file_name()
                .unwrap(),
            "dzn_icd.x86_64.json"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
