#!/usr/bin/env python3
"""GN action script to build the Rust skia-rs-ffi staticlib via Cargo."""

import argparse
import os
import shlex
import shutil
import subprocess
import sys
import tempfile


def _check_gold_linker(compiler: str, extra_ldflags: list[str]) -> bool:
    """Return True if compiler supports -fuse-ld=gold with --threads and --icf=safe."""
    if any(flag.startswith("-fuse-ld=") for flag in extra_ldflags):
        return False
    compiler_cmd = shlex.split(compiler, posix=(os.name != "nt"))
    with tempfile.TemporaryDirectory() as tmpdir:
        out_path = os.path.join(tmpdir, "probe")
        cmd = compiler_cmd + [
            "-fuse-ld=gold",
            "-Wl,--threads",
            "-Wl,--icf=safe",
            "-x",
            "c++",
            "-",
            "-o",
            out_path,
        ]
        try:
            res = subprocess.run(
                cmd,
                input="int main() { return 0; }\n",
                text=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=10,
            )
            return res.returncode == 0
        except (OSError, subprocess.TimeoutExpired):
            return False


def main() -> int:
    if len(sys.argv) >= 3 and sys.argv[1] == "--check-gold":
        print("true" if _check_gold_linker(sys.argv[2], sys.argv[3:]) else "false")
        return 0

    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", required=True)
    parser.add_argument("--target-dir", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--depfile", required=True)
    parser.add_argument("--features", default="")
    parser.add_argument("--relocation-model", default="")
    parser.add_argument("--crt-static", action="store_true")
    parser.add_argument("--target", default="")
    parser.add_argument("--linker", default="")
    args = parser.parse_args()

    env = os.environ.copy()
    cargo_bin = os.path.expanduser("~/.cargo/bin")
    if os.path.isdir(cargo_bin):
        env["PATH"] = cargo_bin + os.pathsep + env.get("PATH", "")

    # Release builds use panic = "abort"; omit unused .eh_frame/.eh_frame_hdr
    # unwind tables (~0.82 MB) unless the caller already set force-unwind-tables.
    # Optionally apply --relocation-model=pie on static Linux executables to
    # avoid unnecessary GOT indirections and relative relocations (~139 KB).
    # Opt-in PGO hooks (default off; zero overhead on normal builds):
    #   SKIA_RUST_PGO_GENERATE=<dir>    -> -C profile-generate=<dir>
    #   SKIA_RUST_PGO_USE=<profdata>    -> -C profile-use=<profdata>
    pgo_generate = env.get("SKIA_RUST_PGO_GENERATE", "").strip()
    pgo_use = env.get("SKIA_RUST_PGO_USE", "").strip()
    if pgo_generate and pgo_use:
        print(
            "build_rust_skia.py: SKIA_RUST_PGO_GENERATE and SKIA_RUST_PGO_USE "
            "cannot be set at the same time",
            file=sys.stderr,
        )
        return 1

    extra_c_flags: list[str] = []
    existing_flags = (
        env["CARGO_ENCODED_RUSTFLAGS"]
        if "CARGO_ENCODED_RUSTFLAGS" in env
        else env.get("RUSTFLAGS", "")
    )
    is_msvc_target = (
        "windows-msvc" in args.target
        if args.target
        else sys.platform == "win32"
    )
    if not is_msvc_target and "force-unwind-tables" not in existing_flags:
        extra_c_flags.append("force-unwind-tables=no")
    if args.relocation_model and "relocation-model" not in existing_flags:
        extra_c_flags.append(f"relocation-model={args.relocation_model}")
    if args.crt_static and "crt-static" not in existing_flags:
        extra_c_flags.append("target-feature=+crt-static")

    pgo_use_path = ""
    if pgo_generate:
        pgo_gen_dir = os.path.abspath(pgo_generate)
        os.makedirs(pgo_gen_dir, exist_ok=True)
        if "profile-generate" not in existing_flags:
            extra_c_flags.append(f"profile-generate={pgo_gen_dir}")
    elif pgo_use:
        pgo_use_path = os.path.abspath(pgo_use)
        if not os.path.isfile(pgo_use_path):
            print(
                f"build_rust_skia.py: SKIA_RUST_PGO_USE file not found: {pgo_use_path}",
                file=sys.stderr,
            )
            return 1
        if "profile-use" not in existing_flags:
            extra_c_flags.append(f"profile-use={pgo_use_path}")

    if extra_c_flags:
        if "CARGO_ENCODED_RUSTFLAGS" in env:
            encoded = env["CARGO_ENCODED_RUSTFLAGS"]
            for flag in extra_c_flags:
                sep = "\x1f" if encoded else ""
                encoded = f"{encoded}{sep}-C\x1f{flag}"
            env["CARGO_ENCODED_RUSTFLAGS"] = encoded
        elif any(any(ch.isspace() for ch in flag) for flag in extra_c_flags):
            tokens = shlex.split(env.pop("RUSTFLAGS", ""), posix=(os.name != "nt"))
            for flag in extra_c_flags:
                tokens.extend(["-C", flag])
            env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(tokens)
        else:
            rustflags = env.get("RUSTFLAGS", "").strip()
            for flag in extra_c_flags:
                rustflags = f"{rustflags} -C {flag}".strip()
            env["RUSTFLAGS"] = rustflags

    manifest = os.path.abspath(args.manifest)
    target_dir = os.path.abspath(args.target_dir)
    output = os.path.abspath(args.output)
    depfile = os.path.abspath(args.depfile)

    cmd = [
        "cargo",
        "build",
        "--release",
        "--manifest-path",
        manifest,
        "--target-dir",
        target_dir,
        "--package",
        "skia-rs-ffi",
        "--no-default-features",
    ]
    if args.features:
        cmd.extend(["--features", args.features])
    if args.target:
        cmd.extend(["--target", args.target])
        if args.linker:
            triple_env = args.target.upper().replace("-", "_")
            env[f"CARGO_TARGET_{triple_env}_LINKER"] = args.linker
    res = subprocess.run(cmd, env=env)
    if res.returncode != 0:
        return res.returncode

    lib_name = "skia_rs_ffi.lib" if is_msvc_target else "libskia_rs_ffi.a"
    profile_dir = (
        os.path.join(target_dir, args.target, "release")
        if args.target
        else os.path.join(target_dir, "release")
    )
    built_lib = os.path.join(profile_dir, lib_name)
    os.makedirs(os.path.dirname(output), exist_ok=True)
    shutil.copy2(built_lib, output)

    # On native Linux ELF:
    # 1. Strip surviving .eh_frame/.gcc_except_table sections (from prebuilt std +
    #    ThinLTO; release builds use panic = "abort" so Rust never unwinds).
    # 2. Localize weak math/compiler_builtins symbols in the Rust staticlib so they
    #    cannot shadow glibc libm symbols (e.g. cbrtf) when linked into C++ binaries.
    if sys.platform.startswith("linux") and not args.target and shutil.which("objcopy"):
        objcopy_cmd = [
            "objcopy",
            "--remove-section=.eh_frame",
            "--remove-section=.rela.eh_frame",
            "--remove-section=.gcc_except_table",
            "--remove-section=.gcc_except_table.*",
            "--remove-section=.rela.gcc_except_table",
            "--remove-section=.rela.gcc_except_table.*",
        ]
        sym_file = None
        if shutil.which("nm"):
            nm_res = subprocess.run(
                ["nm", "-g", "--defined-only", "--format=posix", output],
                capture_output=True,
                text=True,
                check=True,
            )
            weak_syms: set[str] = set()
            for line in nm_res.stdout.splitlines():
                parts = line.split()
                if (
                    len(parts) >= 2
                    and parts[1] == "W"
                    and not parts[0].startswith(
                        ("skia_rs_", "skcms_", "powf_", "__llvm_profile_")
                    )
                ):
                    weak_syms.add(parts[0])
            if weak_syms:
                sym_file = output + ".localize_syms"
                with open(sym_file, "w", encoding="utf-8") as f:
                    for sym in sorted(weak_syms):
                        f.write(sym + "\n")
                objcopy_cmd.append(f"--localize-symbols={sym_file}")
        objcopy_cmd.append(output)
        try:
            subprocess.run(objcopy_cmd, check=True)
        finally:
            if sym_file and os.path.exists(sym_file):
                os.remove(sym_file)

    # Convert Cargo's depfile to reference Ninja's output path.
    dep_name = "skia_rs_ffi.d" if is_msvc_target else "libskia_rs_ffi.d"
    cargo_dep = os.path.join(profile_dir, dep_name)
    deps: set[str] = {manifest}
    if pgo_use_path:
        deps.add(pgo_use_path)
    if os.path.exists(cargo_dep):
        with open(cargo_dep, "r", encoding="utf-8") as f:
            content = f.read()
        for line in content.splitlines():
            if ": " in line:
                _, rhs = line.split(": ", 1)
                for tok in rhs.strip().split():
                    if os.path.exists(tok):
                        deps.add(tok)

    # Also include all Cargo.toml files in the workspace (skipping target/).
    ws_root = os.path.dirname(manifest)
    for root, dirs, files in os.walk(ws_root):
        dirs[:] = [d for d in dirs if d != "target"]
        for fn in files:
            if fn in ("Cargo.toml", "Cargo.lock") or fn.endswith(".rs"):
                deps.add(os.path.join(root, fn))

    def _escape_dep(p: str) -> str:
        if sys.platform == "win32":
            p = p.replace("\\", "/")
        return p.replace(" ", "\\ ")

    os.makedirs(os.path.dirname(depfile), exist_ok=True)
    with open(depfile, "w", encoding="utf-8") as f:
        dep_list = " ".join(_escape_dep(d) for d in sorted(deps))
        f.write(f"{_escape_dep(args.output)}: {dep_list}\n")

    return 0


if __name__ == "__main__":
    sys.exit(main())
