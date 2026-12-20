#![forbid(unsafe_code)]

//! Safe Rust verification harness for `skia-rust`.
//!
//! Verifies:
//! 1. `skia-baseline/` has never changed since the rename commit
//!    (`88e8216d2ccddd50727971ac52939d5dc4feaf75`) and has no modified/untracked files.
//! 2. `skia-rewrite/{gm,tests,dm,bench,include}` are byte-for-byte identical to
//!    `skia-baseline/{gm,tests,dm,bench,include}`.
//! 3. `skia-rewrite/out/Rust/dm` passes with flags from `BASELINE.toml` and its
//!    `dm.json` MD5 hashes match `skia-baseline/out/dm/dm.json` 100%.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const BASELINE_RENAME_COMMIT: &str = "88e8216d2ccddd50727971ac52939d5dc4feaf75";
const PROTECTED_SUBDIRS: &[&str] = &["gm", "tests", "dm", "bench", "include", "resources/sksl"];

struct Args {
    repo_root: PathBuf,
    dm_bin: String,
    write_path: String,
    baseline_json: Option<PathBuf>,
    phase2: bool,
    phase2_only: bool,
    phase2_baseline_json: Option<PathBuf>,
    phase3: bool,
    phase3_only: bool,
    phase3_baseline_tsv: Option<PathBuf>,
    phase4a: bool,
    phase4a_only: bool,
    phase4b: bool,
    phase4b_only: bool,
    phase5: bool,
    phase5_only: bool,
    phase6a: bool,
    skip_protected_check: bool,
    match_filter: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let default_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let mut args = Args {
        repo_root: default_root,
        dm_bin: "out/Rust/dm".to_string(),
        write_path: "out/dm-rust".to_string(),
        baseline_json: None,
        phase2: false,
        phase2_only: false,
        phase2_baseline_json: None,
        phase3: false,
        phase3_only: false,
        phase3_baseline_tsv: None,
        phase4a: false,
        phase4a_only: false,
        phase4b: false,
        phase4b_only: false,
        phase5: false,
        phase5_only: false,
        phase6a: false,
        skip_protected_check: false,
        match_filter: None,
    };

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--repo-root" => {
                args.repo_root = PathBuf::from(it.next().ok_or("--repo-root requires a value")?);
            }
            "--dm-bin" => {
                args.dm_bin = it.next().ok_or("--dm-bin requires a value")?;
            }
            "--write-path" => {
                args.write_path = it.next().ok_or("--write-path requires a value")?;
            }
            "--baseline-json" => {
                args.baseline_json =
                    Some(PathBuf::from(it.next().ok_or("--baseline-json requires a value")?));
            }
            "--phase2" => {
                args.phase2 = true;
            }
            "--phase2-only" => {
                args.phase2 = true;
                args.phase2_only = true;
            }
            "--phase2-baseline-json" => {
                args.phase2_baseline_json = Some(PathBuf::from(
                    it.next().ok_or("--phase2-baseline-json requires a value")?,
                ));
            }
            "--phase3" => {
                args.phase2 = true;
                args.phase3 = true;
            }
            "--phase3-only" => {
                args.phase3 = true;
                args.phase3_only = true;
            }
            "--phase3-baseline-tsv" => {
                args.phase3_baseline_tsv = Some(PathBuf::from(
                    it.next().ok_or("--phase3-baseline-tsv requires a value")?,
                ));
            }
            "--phase4a" => {
                args.phase2 = true;
                args.phase3 = true;
                args.phase4a = true;
            }
            "--phase4a-only" => {
                args.phase4a = true;
                args.phase4a_only = true;
            }
            "--phase4b" | "--phase4b-only" => {
                args.phase4b = true;
                args.phase4b_only = true;
            }
            "--phase4" => {
                args.phase2 = true;
                args.phase3 = true;
                args.phase4a = true;
                args.phase4b = true;
            }
            "--phase5" => {
                args.phase2 = true;
                args.phase3 = true;
                args.phase5 = true;
            }
            "--phase5-only" => {
                args.phase5 = true;
                args.phase5_only = true;
            }
            "--all" | "--phase6a" => {
                args.phase2 = true;
                args.phase3 = true;
                args.phase4a = true;
                args.phase4b = true;
                args.phase5 = true;
                args.phase6a = true;
            }
            "--skip-protected-check" => {
                args.skip_protected_check = true;
            }
            "--match" => {
                args.match_filter = Some(it.next().ok_or("--match requires a value")?);
            }
            "--help" | "-h" => {
                println!(
                    "Usage: verify-dm [--all] [--repo-root PATH] [--dm-bin REL] [--write-path REL] \
                     [--baseline-json PATH] [--phase2] [--phase2-only] \
                     [--phase2-baseline-json PATH] [--phase3] [--phase3-only] \
                     [--phase3-baseline-tsv PATH] [--phase4a] [--phase4a-only] \
                     [--phase4b] [--phase4] [--phase5] [--phase5-only] [--phase6a] \
                     [--match PATTERN] [--skip-protected-check]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }
    Ok(args)
}

fn compare_dirs(dir_a: &Path, dir_b: &Path, rel: &Path, diffs: &mut Vec<String>) {
    let read_entries = |dir: &Path| -> Result<BTreeMap<String, fs::DirEntry>, String> {
        let mut map = BTreeMap::new();
        let iter = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
        for entry in iter {
            let entry = entry.map_err(|e| format!("dir entry {}: {e}", dir.display()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            map.insert(name, entry);
        }
        Ok(map)
    };

    let map_a = match read_entries(dir_a) {
        Ok(m) => m,
        Err(e) => {
            diffs.push(e);
            return;
        }
    };
    let map_b = match read_entries(dir_b) {
        Ok(m) => m,
        Err(e) => {
            diffs.push(e);
            return;
        }
    };

    for name in map_a.keys() {
        if !map_b.contains_key(name) {
            diffs.push(format!("only in skia-baseline: {}", rel.join(name).display()));
        }
    }
    for name in map_b.keys() {
        if !map_a.contains_key(name) {
            diffs.push(format!("only in skia-rewrite:  {}", rel.join(name).display()));
        }
    }

    for (name, ent_a) in &map_a {
        let Some(ent_b) = map_b.get(name) else {
            continue;
        };
        let sub_rel = rel.join(name);
        let path_a = ent_a.path();
        let path_b = ent_b.path();
        let Ok(meta_a) = fs::symlink_metadata(&path_a) else {
            diffs.push(format!("stat failed: {}", path_a.display()));
            continue;
        };
        let Ok(meta_b) = fs::symlink_metadata(&path_b) else {
            diffs.push(format!("stat failed: {}", path_b.display()));
            continue;
        };

        if meta_a.is_dir() && meta_b.is_dir() {
            compare_dirs(&path_a, &path_b, &sub_rel, diffs);
        } else if meta_a.is_file() && meta_b.is_file() {
            if meta_a.len() != meta_b.len() {
                diffs.push(format!("size mismatch: {}", sub_rel.display()));
            } else {
                match (fs::read(&path_a), fs::read(&path_b)) {
                    (Ok(bytes_a), Ok(bytes_b)) if bytes_a == bytes_b => {}
                    (Ok(_), Ok(_)) => diffs.push(format!("content mismatch: {}", sub_rel.display())),
                    _ => diffs.push(format!("read error: {}", sub_rel.display())),
                }
            }
        } else if meta_a.file_type().is_symlink() && meta_b.file_type().is_symlink() {
            if fs::read_link(&path_a).ok() != fs::read_link(&path_b).ok() {
                diffs.push(format!("symlink mismatch: {}", sub_rel.display()));
            }
        } else {
            diffs.push(format!("file type mismatch: {}", sub_rel.display()));
        }
    }
}

fn check_protected_paths(repo_root: &Path) -> Result<(), String> {
    let diff_status = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["diff", "--quiet", BASELINE_RENAME_COMMIT, "--", "skia-baseline"])
        .status()
        .map_err(|e| format!("failed to run git diff: {e}"))?;

    if !diff_status.success() {
        let stat = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["diff", "--stat", BASELINE_RENAME_COMMIT, "--", "skia-baseline"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        return Err(format!(
            "skia-baseline/ has been modified since rename commit:\n{stat}"
        ));
    }

    let porcelain = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["status", "--porcelain", "--", "skia-baseline"])
        .output()
        .map_err(|e| format!("failed to run git status: {e}"))?;

    let status_out = String::from_utf8_lossy(&porcelain.stdout);
    if !status_out.trim().is_empty() {
        return Err(format!(
            "skia-baseline/ has modified or untracked files:\n{status_out}"
        ));
    }

    for sub in PROTECTED_SUBDIRS {
        let base_dir = repo_root.join("skia-baseline").join(sub);
        let rew_dir = repo_root.join("skia-rewrite").join(sub);
        let mut diffs = Vec::new();
        compare_dirs(&base_dir, &rew_dir, Path::new(sub), &mut diffs);
        if !diffs.is_empty() {
            let preview: Vec<String> = diffs.into_iter().take(20).collect();
            return Err(format!(
                "skia-rewrite/{sub} differs from skia-baseline/{sub}:\n  {}",
                preview.join("\n  ")
            ));
        }
    }

    Ok(())
}

/// Read a quoted string key from `BASELINE.toml`.
fn read_toml_str(baseline_toml: &Path, key: &str) -> Result<String, String> {
    let text = fs::read_to_string(baseline_toml)
        .map_err(|e| format!("failed to read {}: {e}", baseline_toml.display()))?;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') || !line.starts_with(key) {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        if lhs.trim() != key {
            continue;
        }
        let rhs = rhs.trim();
        if let Some(rest) = rhs.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                return Ok(rest[..end].to_string());
            }
        }
    }
    Err(format!("{key} not found in {}", baseline_toml.display()))
}

/// Minimal strict JSON parser for Skia `dm.json` (`results[*].{key.{config,source_type,name}, md5}`).
enum JsonVal {
    Null,
    Bool,
    Num,
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => {
                self.expect_lit(b"true")?;
                Ok(JsonVal::Bool)
            }
            Some(b'f') => {
                self.expect_lit(b"false")?;
                Ok(JsonVal::Bool)
            }
            Some(b'n') => {
                self.expect_lit(b"null")?;
                Ok(JsonVal::Null)
            }
            Some(b'-' | b'0'..=b'9') => {
                self.skip_num();
                Ok(JsonVal::Num)
            }
            other => Err(format!("unexpected JSON byte {other:?} at {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("expected literal at {}", self.pos))
        }
    }

    fn skip_num(&mut self) {
        self.skip_ws();
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(format!("expected '\"' at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "unterminated escape".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(
                                self.bytes
                                    .get(self.pos..self.pos + 4)
                                    .ok_or_else(|| "short \\u escape".to_string())?,
                            )
                            .map_err(|e| e.to_string())?;
                            self.pos += 4;
                            let code =
                                u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        other => return Err(format!("bad escape byte {other}")),
                    }
                }
                _ => out.push(b as char),
            }
        }
        Err("unterminated string".to_string())
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                other => return Err(format!("expected ',' or ']' got {other:?} at {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            let k = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val()?;
            map.insert(k, v);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                other => return Err(format!("expected ',' or '}}' got {other:?} at {}", self.pos)),
            }
        }
    }
}

type DmKey = (String, String, String, String);

fn get_str<'a>(obj: &'a BTreeMap<String, JsonVal>, key: &str) -> Option<&'a str> {
    match obj.get(key) {
        Some(JsonVal::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn load_dm_hashes(path: &Path) -> Result<BTreeMap<DmKey, String>, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let root = JsonParser::new(&text).parse_val()?;
    let JsonVal::Obj(root_obj) = root else {
        return Err("dm.json root is not an object".to_string());
    };
    let Some(JsonVal::Arr(results)) = root_obj.get("results") else {
        return Err("dm.json missing 'results' array".to_string());
    };
    let mut map = BTreeMap::new();
    for entry in results {
        let JsonVal::Obj(obj) = entry else { continue };
        let Some(JsonVal::Obj(key_obj)) = obj.get("key") else { continue };
        let Some(md5) = get_str(obj, "md5") else { continue };
        let cfg = get_str(key_obj, "config").unwrap_or("").to_string();
        let src = get_str(key_obj, "source_type").unwrap_or("").to_string();
        let opts = get_str(key_obj, "source_options").unwrap_or("").to_string();
        let name = get_str(key_obj, "name").unwrap_or("").to_string();
        map.insert((cfg, src, opts, name), md5.to_string());
    }
    Ok(map)
}

#[allow(clippy::too_many_arguments)]
fn run_and_verify_suite(
    label: &str,
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    raw_flags: &str,
    write_path_rel: &str,
    ref_json: &Path,
    match_filter: Option<&str>,
    skip_matching_pngs: bool,
    extra_env: &[(&str, &str)],
) -> Result<(), String> {
    let tokens: Vec<&str> = raw_flags.split_whitespace().collect();
    let mut dm_flags: Vec<String> = Vec::new();
    let mut match_args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i] == "--writePath" || tokens[i] == "-w" {
            i += 2;
            continue;
        }
        if tokens[i] == "--match" {
            i += 1;
            while i < tokens.len() && !tokens[i].starts_with("--") {
                match_args.push(tokens[i].to_string());
                i += 1;
            }
            continue;
        }
        dm_flags.push(tokens[i].to_string());
        i += 1;
    }

    let write_dir = rewrite_dir.join(write_path_rel);
    if write_dir.starts_with(repo_root.join("skia-baseline")) {
        return Err("--write-path must NEVER point inside skia-baseline/".to_string());
    }
    fs::create_dir_all(&write_dir)
        .map_err(|e| format!("failed to create {}: {e}", write_dir.display()))?;

    let ref_map = load_dm_hashes(ref_json)?;

    dm_flags.push("--writePath".to_string());
    dm_flags.push(write_path_rel.to_string());

    if skip_matching_pngs {
        // Tell DM not to write PNG files for hashes already matching the baseline
        // (dm.json still records every result), avoiding gigabytes of redundant PNG I/O.
        let mut unique_hashes: BTreeSet<&str> = BTreeSet::new();
        for md5 in ref_map.values() {
            unique_hashes.insert(md5.as_str());
        }
        let hashes_file = write_dir.join("uninteresting_hashes.txt");
        let mut buf = String::with_capacity(unique_hashes.len() * 33);
        for h in unique_hashes {
            buf.push_str(h);
            buf.push('\n');
        }
        fs::write(&hashes_file, buf)
            .map_err(|e| format!("failed to write {}: {e}", hashes_file.display()))?;
        dm_flags.push("--uninterestingHashesFile".to_string());
        dm_flags.push(hashes_file.to_string_lossy().into_owned());
    }

    if let Some(m) = match_filter {
        match_args.push(m.to_string());
    }
    if !match_args.is_empty() {
        dm_flags.push("--match".to_string());
        dm_flags.extend(match_args);
    }

    println!("Running ({label}): {} {}", dm_bin.display(), dm_flags.join(" "));
    let mut cmd = Command::new(dm_bin);
    cmd.args(&dm_flags).current_dir(rewrite_dir);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to execute {}: {e}", dm_bin.display()))?;
    if !status.success() {
        return Err(format!("{label}: DM exited with status {status}"));
    }

    let cur_json = write_dir.join("dm.json");
    let cur_map = load_dm_hashes(&cur_json)?;

    if match_filter.is_some() {
        let mut matched = 0usize;
        let mut mismatched = Vec::new();
        for (k, actual) in &cur_map {
            if let Some(expected) = ref_map.get(k) {
                if expected == actual {
                    matched += 1;
                } else {
                    mismatched.push((k, expected, actual));
                }
            }
        }
        println!("Filtered {label}: {matched}/{} match", cur_map.len());
        if !mismatched.is_empty() {
            for (k, expected, actual) in mismatched.iter().take(20) {
                eprintln!("  MISMATCH {k:?}: expected {expected}, got {actual}");
            }
            return Err(format!("{} filtered {label} mismatches", mismatched.len()));
        }
        return Ok(());
    }

    let total = ref_map.len();
    let mut matched = 0usize;
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    for (k, expected) in &ref_map {
        match cur_map.get(k) {
            None => missing.push(k),
            Some(actual) if actual == expected => matched += 1,
            Some(actual) => mismatched.push((k, expected, actual)),
        }
    }
    let ref_keys: BTreeSet<&DmKey> = ref_map.keys().collect();
    let extra: Vec<&DmKey> = cur_map.keys().filter(|k| !ref_keys.contains(k)).collect();

    println!("{label}: {matched}/{total} match");
    if !missing.is_empty() {
        eprintln!("  MISSING ({}): {:?}", missing.len(), &missing[..missing.len().min(10)]);
    }
    if !extra.is_empty() {
        eprintln!("  EXTRA ({}): {:?}", extra.len(), &extra[..extra.len().min(10)]);
    }
    if !mismatched.is_empty() {
        eprintln!("  MISMATCHED ({}):", mismatched.len());
        for (k, expected, actual) in mismatched.iter().take(20) {
            eprintln!("    {k:?}: expected {expected}, got {actual}");
        }
    }

    if matched == total && missing.is_empty() && extra.is_empty() && mismatched.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{label} verification failed: {matched}/{total} match, {} missing, {} extra, {} mismatched",
            missing.len(),
            extra.len(),
            mismatched.len()
        ))
    }
}

type SkslKey = (String, String);
type SkslVal = (String, String, String);

fn load_sksl_tsv(path: &Path) -> Result<BTreeMap<SkslKey, SkslVal>, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let mut map = BTreeMap::new();
    for (idx, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 5 {
            return Err(format!(
                "{}:{}: expected 5 TSV columns, got {}",
                path.display(),
                idx + 1,
                cols.len()
            ));
        }
        map.insert(
            (cols[0].to_string(), cols[1].to_string()),
            (cols[2].to_string(), cols[3].to_string(), cols[4].to_string()),
        );
    }
    Ok(map)
}

fn needs_rebuild(target: &Path, inputs: &[PathBuf]) -> bool {
    let Ok(target_meta) = fs::metadata(target) else {
        return true;
    };
    let Ok(target_mtime) = target_meta.modified() else {
        return true;
    };
    for inp in inputs {
        let Ok(meta) = fs::metadata(inp) else {
            return true;
        };
        let Ok(mtime) = meta.modified() else {
            return true;
        };
        if mtime > target_mtime {
            return true;
        }
    }
    false
}

fn run_and_verify_phase3_sksl(
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    write_path_rel: &str,
    ref_tsv: &Path,
) -> Result<(), String> {
    let out_dir = dm_bin
        .parent()
        .ok_or_else(|| format!("cannot determine build dir from {}", dm_bin.display()))?;
    let driver_src = repo_root.join("tools/verify_sksl/sksl_dump.cpp");
    let libskia = out_dir.join("libskia.a");
    let libffi = out_dir.join("libskia_rs_ffi.a");
    let libperfetto = out_dir.join("libperfetto.a");
    let libzlib = out_dir.join("libzlib.a");
    let sksl_dump_bin = out_dir.join("sksl_dump");

    let mut inputs = vec![driver_src.clone(), libskia.clone()];
    if libffi.exists() {
        inputs.push(libffi.clone());
    }
    if needs_rebuild(&sksl_dump_bin, &inputs) {
        println!(
            "Building Phase 3 SkSL driver: {} -> {}",
            driver_src.display(),
            sksl_dump_bin.display()
        );
        let mut cmd = Command::new("c++");
        cmd.args([
            "-std=c++20",
            "-O2",
            "-fno-rtti",
            "-DNDEBUG",
            "-DSK_GANESH",
            "-DSKIA_IMPLEMENTATION=1",
        ])
        .arg(format!("-I{}", rewrite_dir.display()))
        .arg(&driver_src)
        .args(["-Wl,--gc-sections", "-Wl,--start-group"])
        .arg(&libskia);
        if libffi.exists() {
            cmd.arg(&libffi);
        }
        if libperfetto.exists() {
            cmd.arg(&libperfetto);
        }
        if libzlib.exists() {
            cmd.arg(&libzlib);
        }
        cmd.args(["-Wl,--end-group", "-lpthread", "-lm", "-ldl", "-o"])
            .arg(&sksl_dump_bin);
        let status = cmd
            .status()
            .map_err(|e| format!("failed to invoke c++ for sksl_dump: {e}"))?;
        if !status.success() {
            return Err(format!("compiling sksl_dump failed with status {status}"));
        }
    }

    let write_dir = rewrite_dir.join(format!("{write_path_rel}-phase3"));
    if write_dir.starts_with(repo_root.join("skia-baseline")) {
        return Err("--write-path must NEVER point inside skia-baseline/".to_string());
    }
    fs::create_dir_all(&write_dir)
        .map_err(|e| format!("failed to create {}: {e}", write_dir.display()))?;
    let cur_tsv = write_dir.join("sksl_hashes.tsv");
    let sksl_dir = rewrite_dir.join("resources/sksl");

    println!(
        "Running (Phase 3 SkSL): {} {} {}",
        sksl_dump_bin.display(),
        sksl_dir.display(),
        cur_tsv.display()
    );
    let status = Command::new(&sksl_dump_bin)
        .arg(&sksl_dir)
        .arg(&cur_tsv)
        .status()
        .map_err(|e| format!("failed to execute {}: {e}", sksl_dump_bin.display()))?;
    if !status.success() {
        return Err(format!("sksl_dump exited with status {status}"));
    }

    let ref_map = load_sksl_tsv(ref_tsv)?;
    let cur_map = load_sksl_tsv(&cur_tsv)?;

    let total = ref_map.len();
    let mut matched = 0usize;
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    for (k, expected) in &ref_map {
        match cur_map.get(k) {
            None => missing.push(k),
            Some(actual) if actual == expected => matched += 1,
            Some(actual) => mismatched.push((k, expected, actual)),
        }
    }
    let ref_keys: BTreeSet<&SkslKey> = ref_map.keys().collect();
    let extra: Vec<&SkslKey> = cur_map.keys().filter(|k| !ref_keys.contains(k)).collect();

    println!("Phase 3 (SkSL): {matched}/{total} match");
    if !missing.is_empty() {
        eprintln!(
            "  MISSING ({}): {:?}",
            missing.len(),
            &missing[..missing.len().min(10)]
        );
    }
    if !extra.is_empty() {
        eprintln!(
            "  EXTRA ({}): {:?}",
            extra.len(),
            &extra[..extra.len().min(10)]
        );
    }
    if !mismatched.is_empty() {
        eprintln!("  MISMATCHED ({}):", mismatched.len());
        for (k, expected, actual) in mismatched.iter().take(20) {
            eprintln!("    {k:?}: expected {expected:?}, got {actual:?}");
        }
    }

    if matched == total && missing.is_empty() && extra.is_empty() && mismatched.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Phase 3 (SkSL) verification failed: {matched}/{total} match, {} missing, {} extra, {} mismatched",
            missing.len(),
            extra.len(),
            mismatched.len()
        ))
    }
}

const PHASE4A_GPU_ENV: &[(&str, &str)] = &[
    ("LP_NUM_THREADS", "1"),
    ("VK_ICD_FILENAMES", "/usr/share/vulkan/icd.d/lvp_icd.x86_64.json"),
    ("LIBGL_ALWAYS_SOFTWARE", "1"),
    ("EGL_PLATFORM", "surfaceless"),
];

fn run_and_verify_phase4a(
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    write_path_rel: &str,
    match_filter: Option<&str>,
) -> Result<(), String> {
    let gpu_configs: &[(&str, &str)] = &[
        ("Phase 4A (vk)", "vk"),
        ("Phase 4A (gl)", "gl"),
        ("Phase 4A (gles)", "gles"),
        ("Phase 4A (mock)", "mock"),
    ];

    let mut errors: Vec<String> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for &(label, cfg) in gpu_configs {
            let h = s.spawn(move || {
                let raw_flags = format!(
                    "--src gm --config {cfg} --match ~^graphite-replay$ ~^graphitestart$ ~^wacky_yuv_formats_fromimages$ ~^wacky_yuv_formats_limited_fromimages$"
                );
                let ref_json = repo_root.join(format!("baselines/phase4-gpu/{cfg}/dm.json"));
                let sub_write = format!("{write_path_rel}-p4a-{cfg}");
                run_and_verify_suite(
                    label,
                    repo_root,
                    rewrite_dir,
                    dm_bin,
                    &raw_flags,
                    &sub_write,
                    &ref_json,
                    match_filter,
                    true,
                    PHASE4A_GPU_ENV,
                )
            });
            handles.push(h);
        }

        let test_handle = s.spawn(move || -> Result<(), String> {
            let mut dm_flags: Vec<String> = vec![
                "--src".to_string(),
                "tests".to_string(),
                "--nocpu".to_string(),
                "--nographite".to_string(),
                "--match".to_string(),
                "~SkRuntimeBlender_Ganesh".to_string(),
            ];
            if let Some(m) = match_filter {
                dm_flags.push(m.to_string());
            }
            println!(
                "Running (Phase 4A GPU tests): {} {}",
                dm_bin.display(),
                dm_flags.join(" ")
            );
            let mut cmd = Command::new(dm_bin);
            cmd.args(&dm_flags).current_dir(rewrite_dir);
            for (k, v) in PHASE4A_GPU_ENV {
                cmd.env(k, v);
            }
            let status = cmd
                .status()
                .map_err(|e| format!("failed to execute {}: {e}", dm_bin.display()))?;
            if !status.success() {
                return Err(format!("Phase 4A GPU tests: DM exited with status {status}"));
            }
            println!("Phase 4A (GPU tests): passed");
            Ok(())
        });
        handles.push(test_handle);

        for h in handles {
            match h.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => errors.push(e),
                Err(_) => errors.push("Phase 4A verification worker panicked".to_string()),
            }
        }
    });

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[allow(clippy::too_many_arguments)]
fn run_and_verify_sharded_suite(
    label: &str,
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    cfg: &str,
    excludes: &[&str],
    shards: usize,
    write_path_rel: &str,
    ref_json: &Path,
    match_filter: Option<&str>,
    extra_env: &[(&str, &str)],
) -> Result<(), String> {
    let write_dir = rewrite_dir.join(write_path_rel);
    if write_dir.starts_with(repo_root.join("skia-baseline")) {
        return Err("--write-path must NEVER point inside skia-baseline/".to_string());
    }
    fs::create_dir_all(&write_dir)
        .map_err(|e| format!("failed to create {}: {e}", write_dir.display()))?;

    let ref_map = load_dm_hashes(ref_json)?;

    let mut unique_hashes: BTreeSet<&str> = BTreeSet::new();
    for md5 in ref_map.values() {
        unique_hashes.insert(md5.as_str());
    }
    let hashes_file = write_dir.join("uninteresting_hashes.txt");
    let mut buf = String::with_capacity(unique_hashes.len() * 33);
    for h in unique_hashes {
        buf.push_str(h);
        buf.push('\n');
    }
    fs::write(&hashes_file, buf)
        .map_err(|e| format!("failed to write {}: {e}", hashes_file.display()))?;

    let actual_shards = if match_filter.is_some() { 1 } else { shards };
    let mut cur_map: BTreeMap<DmKey, String> = BTreeMap::new();
    let mut errors: Vec<String> = Vec::new();

    println!(
        "Running ({label}, {actual_shards} shard(s)): {} --src gm --config {cfg}",
        dm_bin.display()
    );

    let hashes_path_str = hashes_file.to_string_lossy().into_owned();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(actual_shards);
        for shard_idx in 0..actual_shards {
            let sub_rel = format!("{write_path_rel}-s{shard_idx}");
            let hashes_arg = hashes_path_str.clone();
            let h = s.spawn(move || -> Result<BTreeMap<DmKey, String>, String> {
                let sub_dir = rewrite_dir.join(&sub_rel);
                fs::create_dir_all(&sub_dir)
                    .map_err(|e| format!("failed to create {}: {e}", sub_dir.display()))?;
                let mut dm_flags: Vec<String> = vec![
                    "--src".to_string(),
                    "gm".to_string(),
                    "--config".to_string(),
                    cfg.to_string(),
                    "--writePath".to_string(),
                    sub_rel,
                    "--uninterestingHashesFile".to_string(),
                    hashes_arg,
                ];
                if actual_shards > 1 {
                    dm_flags.push("--shards".to_string());
                    dm_flags.push(actual_shards.to_string());
                    dm_flags.push("--shard".to_string());
                    dm_flags.push(shard_idx.to_string());
                }
                if !excludes.is_empty() || match_filter.is_some() {
                    dm_flags.push("--match".to_string());
                    for ex in excludes {
                        dm_flags.push((*ex).to_string());
                    }
                    if let Some(m) = match_filter {
                        dm_flags.push(m.to_string());
                    }
                }
                let mut cmd = Command::new(dm_bin);
                cmd.args(&dm_flags).current_dir(rewrite_dir);
                for (k, v) in extra_env {
                    cmd.env(k, v);
                }
                let status = cmd
                    .status()
                    .map_err(|e| format!("failed to execute {}: {e}", dm_bin.display()))?;
                if !status.success() {
                    return Err(format!(
                        "{label} shard {shard_idx}/{actual_shards}: DM exited with status {status}"
                    ));
                }
                load_dm_hashes(&sub_dir.join("dm.json"))
            });
            handles.push(h);
        }
        for h in handles {
            match h.join() {
                Ok(Ok(part)) => cur_map.extend(part),
                Ok(Err(e)) => errors.push(e),
                Err(_) => errors.push(format!("{label} shard worker panicked")),
            }
        }
    });

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    if match_filter.is_some() {
        let mut matched = 0usize;
        let mut mismatched = Vec::new();
        for (k, actual) in &cur_map {
            if let Some(expected) = ref_map.get(k) {
                if expected == actual {
                    matched += 1;
                } else {
                    mismatched.push((k, expected, actual));
                }
            }
        }
        println!("Filtered {label}: {matched}/{} match", cur_map.len());
        if !mismatched.is_empty() {
            for (k, expected, actual) in mismatched.iter().take(20) {
                eprintln!("  MISMATCH {k:?}: expected {expected}, got {actual}");
            }
            return Err(format!("{} filtered {label} mismatches", mismatched.len()));
        }
        return Ok(());
    }

    let total = ref_map.len();
    let mut matched = 0usize;
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    for (k, expected) in &ref_map {
        match cur_map.get(k) {
            None => missing.push(k),
            Some(actual) if actual == expected => matched += 1,
            Some(actual) => mismatched.push((k, expected, actual)),
        }
    }
    let ref_keys: BTreeSet<&DmKey> = ref_map.keys().collect();
    let extra: Vec<&DmKey> = cur_map.keys().filter(|k| !ref_keys.contains(k)).collect();

    println!("{label}: {matched}/{total} match");
    if !missing.is_empty() {
        eprintln!(
            "  MISSING ({}): {:?}",
            missing.len(),
            &missing[..missing.len().min(10)]
        );
    }
    if !extra.is_empty() {
        eprintln!(
            "  EXTRA ({}): {:?}",
            extra.len(),
            &extra[..extra.len().min(10)]
        );
    }
    if !mismatched.is_empty() {
        eprintln!("  MISMATCHED ({}):", mismatched.len());
        for (k, expected, actual) in mismatched.iter().take(20) {
            eprintln!("    {k:?}: expected {expected}, got {actual}");
        }
    }

    if matched == total && missing.is_empty() && extra.is_empty() && mismatched.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{label} verification failed: {matched}/{total} match, {} missing, {} extra, {} mismatched",
            missing.len(),
            extra.len(),
            mismatched.len()
        ))
    }
}

fn run_and_verify_phase4b(
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    write_path_rel: &str,
    match_filter: Option<&str>,
) -> Result<(), String> {
    const GRVK_EXCLUDES: &[&str] = &[
        "~^PlusMergesAA$",
        "~^aaxfermodes$",
        "~^dstreadshuffle$",
        "~^pathops_blend$",
        "~^pictures$",
    ];
    const GRDAWN_EXCLUDES: &[&str] = &[
        "~^PlusMergesAA$",
        "~^aaxfermodes$",
        "~^dstreadshuffle$",
        "~^pathops_blend$",
        "~^pictures$",
    ];

    run_and_verify_sharded_suite(
        "Phase 4B (grvk)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "grvk",
        GRVK_EXCLUDES,
        6,
        &format!("{write_path_rel}-p4b-grvk"),
        &repo_root.join("baselines/phase4-gpu/grvk/dm.json"),
        match_filter,
        PHASE4A_GPU_ENV,
    )?;

    run_and_verify_sharded_suite(
        "Phase 4B (grdawn_vk)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "grdawn_vk",
        GRDAWN_EXCLUDES,
        6,
        &format!("{write_path_rel}-p4b-grdawn_vk"),
        &repo_root.join("baselines/phase4-gpu/grdawn_vk/dm.json"),
        match_filter,
        PHASE4A_GPU_ENV,
    )?;

    let test_shards = if match_filter.is_some() { 1 } else { 4 };
    println!(
        "Running (Phase 4B Graphite tests, {test_shards} shard(s)): {} --src tests --nocpu --nogpu --graphite",
        dm_bin.display()
    );
    let mut errors: Vec<String> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(test_shards);
        for shard_idx in 0..test_shards {
            let h = s.spawn(move || -> Result<(), String> {
                let mut dm_flags: Vec<String> = vec![
                    "--src".to_string(),
                    "tests".to_string(),
                    "--nocpu".to_string(),
                    "--nogpu".to_string(),
                    "--graphite".to_string(),
                    "--match".to_string(),
                    "~PaintParamsKeyTestReduced".to_string(),
                    "~BigImageTest_Graphite".to_string(),
                ];
                if let Some(m) = match_filter {
                    dm_flags.push(m.to_string());
                }
                if test_shards > 1 {
                    dm_flags.push("--shards".to_string());
                    dm_flags.push(test_shards.to_string());
                    dm_flags.push("--shard".to_string());
                    dm_flags.push(shard_idx.to_string());
                }
                let mut cmd = Command::new(dm_bin);
                cmd.args(&dm_flags).current_dir(rewrite_dir);
                for (k, v) in PHASE4A_GPU_ENV {
                    cmd.env(k, v);
                }
                let status = cmd
                    .status()
                    .map_err(|e| format!("failed to execute {}: {e}", dm_bin.display()))?;
                if !status.success() {
                    return Err(format!(
                        "Phase 4B Graphite tests shard {shard_idx}/{test_shards}: DM exited with status {status}"
                    ));
                }
                Ok(())
            });
            handles.push(h);
        }
        for h in handles {
            match h.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => errors.push(e),
                Err(_) => errors.push("Phase 4B Graphite test worker panicked".to_string()),
            }
        }
    });
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    println!("Phase 4B (Graphite tests): passed");
    Ok(())
}

fn run_and_verify_phase5(
    repo_root: &Path,
    rewrite_dir: &Path,
    dm_bin: &Path,
    write_path_rel: &str,
    match_filter: Option<&str>,
) -> Result<(), String> {
    // 1. Lottie / Skottie animations (187 JSON animations through jsonreader + skresources + sksg + skottie)
    run_and_verify_suite(
        "Phase 5 (lottie)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "--resourcePath resources --src lottie --lotties resources/skottie --config 8888 --nogpu --nographite",
        &format!("{write_path_rel}-p5-lottie"),
        &repo_root.join("baselines/phase5-modules/lottie/dm.json"),
        match_filter,
        true,
        &[],
    )?;

    // 2. SVG DOM rendering (14 SVGs through src/xml + modules/svg + skresources + skshaper)
    run_and_verify_suite(
        "Phase 5 (svg-dom)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "--resourcePath resources --src svg --svgs resources resources/fonts/svg resources/fonts/svg/planets --config 8888 --nogpu --nographite",
        &format!("{write_path_rel}-p5-svg-dom"),
        &repo_root.join("baselines/phase5-modules/svg-dom/dm.json"),
        match_filter,
        true,
        &[],
    )?;

    // 3. PDF sink export (979 deterministic PDF GM byte-streams through src/pdf)
    run_and_verify_suite(
        "Phase 5 (pdf)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "--resourcePath resources --src gm --config pdf --nogpu --nographite --match ~^graphite-replay$ ~^graphitestart$ ~^rectangle_texture$ ~^render_to_mipmapped_yuv_image_planes$ ~^wacky_yuv_formats_fromimages$ ~^wacky_yuv_formats_limited_fromimages$ ~^ycbcrimage$",
        &format!("{write_path_rel}-p5-pdf"),
        &repo_root.join("baselines/phase5-modules/pdf/dm.json"),
        match_filter,
        true,
        &[],
    )?;

    // 4. SVG sink export (979 deterministic SVG GM XML streams through src/svg + src/xml; --threads 0 for deterministic element IDs)
    run_and_verify_suite(
        "Phase 5 (svg-write)",
        repo_root,
        rewrite_dir,
        dm_bin,
        "--resourcePath resources --threads 0 --src gm --config svg --nogpu --nographite --match ~^graphite-replay$ ~^graphitestart$ ~^rectangle_texture$ ~^render_to_mipmapped_yuv_image_planes$ ~^wacky_yuv_formats_fromimages$ ~^wacky_yuv_formats_limited_fromimages$ ~^ycbcrimage$",
        &format!("{write_path_rel}-p5-svg-write"),
        &repo_root.join("baselines/phase5-modules/svg-write/dm.json"),
        match_filter,
        true,
        &[],
    )?;

    Ok(())
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let repo_root = fs::canonicalize(&args.repo_root)
        .map_err(|e| format!("invalid repo root {}: {e}", args.repo_root.display()))?;
    let rewrite_dir = repo_root.join("skia-rewrite");

    if !args.skip_protected_check {
        check_protected_paths(&repo_root)?;
    }

    let dm_bin = rewrite_dir.join(&args.dm_bin);
    let baseline_toml = repo_root.join("BASELINE.toml");

    let run_only_sub = args.phase2_only
        || args.phase3_only
        || args.phase4a_only
        || args.phase4b_only
        || args.phase5_only;

    if !run_only_sub {
        let raw_flags = format!(
            "{} --nographite --match ~^graphite-replay$ ~^graphitestart$",
            read_toml_str(&baseline_toml, "dm_flags")?
        );
        let ref_json = args
            .baseline_json
            .unwrap_or_else(|| repo_root.join("skia-baseline/out/dm/dm.json"));
        run_and_verify_suite(
            "DM",
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &raw_flags,
            &args.write_path,
            &ref_json,
            args.match_filter.as_deref(),
            true,
            &[],
        )?;
    }

    if args.phase2
        && !args.phase3_only
        && !args.phase4a_only
        && !args.phase4b_only
        && !args.phase5_only
    {
        let raw_flags = read_toml_str(&baseline_toml, "dm_phase2_flags")?;
        let ref_json = args
            .phase2_baseline_json
            .unwrap_or_else(|| repo_root.join("baselines/phase2-dm/dm.json"));
        let p2_write = format!("{}-phase2", args.write_path);
        run_and_verify_suite(
            "DM Phase 2 (image/colorImage)",
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &raw_flags,
            &p2_write,
            &ref_json,
            args.match_filter.as_deref(),
            true,
            &[],
        )?;
    }

    if args.phase3 && !args.phase4a_only && !args.phase4b_only && !args.phase5_only {
        let ref_tsv = args
            .phase3_baseline_tsv
            .unwrap_or_else(|| repo_root.join("baselines/phase3-sksl/sksl_hashes.tsv"));
        run_and_verify_phase3_sksl(
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &args.write_path,
            &ref_tsv,
        )?;
    }

    if args.phase4a && !args.phase4b_only && !args.phase5_only {
        run_and_verify_phase4a(
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &args.write_path,
            args.match_filter.as_deref(),
        )?;
    }

    if args.phase4b && !args.phase5_only {
        run_and_verify_phase4b(
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &args.write_path,
            args.match_filter.as_deref(),
        )?;
    }

    if args.phase5 {
        run_and_verify_phase5(
            &repo_root,
            &rewrite_dir,
            &dm_bin,
            &args.write_path,
            args.match_filter.as_deref(),
        )?;
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            ExitCode::FAILURE
        }
    }
}
