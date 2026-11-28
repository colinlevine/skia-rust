//! Complete SkSL `Compiler` orchestration, settings finalization, module mapping,
//! optimization/finalization pass scheduling, and caret-underline error formatting
//! (`SkSLCompiler.cpp`) in safe Rust.

use crate::types::{OverrideFlag, ProgramKind, DEFAULT_INLINE_THRESHOLD};

/// Mirrors the `ModuleLoader::load*Module` dispatch in `Compiler::moduleForProgramKind`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaderModuleKind {
    Fragment = 0,
    Vertex = 1,
    Compute = 2,
    GraphiteFragment = 3,
    GraphiteVertex = 4,
    PrivateRTShader = 5,
    Public = 6,
}

/// Maps `SkSL::ProgramKind` to the module loader method.
/// Mirrors `Compiler::moduleForProgramKind`.
pub fn module_for_program_kind(kind: ProgramKind) -> LoaderModuleKind {
    match kind {
        ProgramKind::Fragment => LoaderModuleKind::Fragment,
        ProgramKind::Vertex => LoaderModuleKind::Vertex,
        ProgramKind::Compute => LoaderModuleKind::Compute,
        ProgramKind::GraphiteFragment => LoaderModuleKind::GraphiteFragment,
        ProgramKind::GraphiteVertex => LoaderModuleKind::GraphiteVertex,
        ProgramKind::PrivateRuntimeBlender
        | ProgramKind::PrivateRuntimeColorFilter
        | ProgramKind::PrivateRuntimeShader => LoaderModuleKind::PrivateRTShader,
        ProgramKind::RuntimeColorFilter
        | ProgramKind::RuntimeShader
        | ProgramKind::RuntimeBlender
        | ProgramKind::MeshVertex
        | ProgramKind::MeshFragment => LoaderModuleKind::Public,
    }
}

/// Subset of `SkSL::ProgramSettings` mutated by `Compiler::FinalizeSettings`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinalizedSettings {
    pub inline_threshold: i32,
    pub optimize: bool,
    pub remove_dead_functions: bool,
    pub remove_dead_variables: bool,
    pub allow_narrowing_conversions: bool,
}

/// Exact port of `Compiler::FinalizeSettings`.
pub fn finalize_settings(
    settings: &mut FinalizedSettings,
    kind: ProgramKind,
    optimizer_override: OverrideFlag,
    inliner_override: OverrideFlag,
) {
    match optimizer_override {
        OverrideFlag::Default => {}
        OverrideFlag::Off => settings.optimize = false,
        OverrideFlag::On => settings.optimize = true,
    }

    match inliner_override {
        OverrideFlag::Default => {}
        OverrideFlag::Off => settings.inline_threshold = 0,
        OverrideFlag::On => {
            if settings.inline_threshold == 0 {
                settings.inline_threshold = DEFAULT_INLINE_THRESHOLD;
            }
        }
    }

    // Disable optimization settings that depend on a parent setting which has been disabled.
    settings.inline_threshold *= i32::from(settings.optimize);
    settings.remove_dead_functions &= settings.optimize;
    settings.remove_dead_variables &= settings.optimize;

    // Runtime effects always allow narrowing conversions.
    if kind.is_runtime_effect() {
        settings.allow_narrowing_conversions = true;
    }
}

/// Optimization pass step identifier for `Compiler::optimize` and
/// `Compiler::optimizeModuleBeforeMinifying`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompilerPass {
    // Program::optimize passes
    RunInlinerOnce = 1,
    EliminateUnreachableCode = 2,
    LoopEliminateDeadFunctions = 3,
    LoopEliminateDeadLocalVariables = 4,
    LoopEliminateDeadGlobalVariables = 5,
    // Module minify-only passes
    RenamePrivateSymbols = 6,
    ReplaceConstVarsWithLiterals = 7,
    LoopEliminateDeadGlobalVariablesPrivateOnly = 8,
    EliminateEmptyStatements = 9,
    EliminateUnnecessaryBraces = 10,
    ReplaceSplatCastsWithSwizzles = 11,
    // Finalization passes
    FindAndDeclareBuiltinFunctions = 12,
    FindAndDeclareBuiltinVariables = 13,
    FindAndDeclareBuiltinStructs = 14,
    DoFinalizationChecks = 15,
    ValidateIndexingForES2IfNoErrors = 16,
    CheckProgramStructureIfNoErrors = 17,
}

/// Returns the ordered optimization pass plan for `Compiler::optimize(Program&)`.
pub fn program_optimize_plan(optimize: bool, has_errors: bool, optimize_size: bool) -> Vec<CompilerPass> {
    if !optimize || has_errors {
        return Vec::new();
    }
    let mut plan = Vec::with_capacity(5);
    if !optimize_size {
        plan.push(CompilerPass::RunInlinerOnce);
    }
    plan.push(CompilerPass::EliminateUnreachableCode);
    plan.push(CompilerPass::LoopEliminateDeadFunctions);
    plan.push(CompilerPass::LoopEliminateDeadLocalVariables);
    plan.push(CompilerPass::LoopEliminateDeadGlobalVariables);
    plan
}

/// Returns the ordered optimization pass plan for `Compiler::optimizeModuleBeforeMinifying`.
pub fn module_minify_plan(kind: ProgramKind, shrink_symbols: bool) -> Vec<CompilerPass> {
    let mut plan = Vec::with_capacity(10);
    if shrink_symbols {
        plan.push(CompilerPass::RenamePrivateSymbols);
        plan.push(CompilerPass::ReplaceConstVarsWithLiterals);
    }
    plan.push(CompilerPass::EliminateUnreachableCode);
    if kind == ProgramKind::RuntimeShader {
        plan.push(CompilerPass::LoopEliminateDeadFunctions);
    }
    plan.push(CompilerPass::LoopEliminateDeadLocalVariables);
    if kind.is_runtime_effect() {
        plan.push(CompilerPass::LoopEliminateDeadGlobalVariables);
    } else {
        plan.push(CompilerPass::LoopEliminateDeadGlobalVariablesPrivateOnly);
    }
    plan.push(CompilerPass::EliminateEmptyStatements);
    plan.push(CompilerPass::EliminateUnnecessaryBraces);
    plan.push(CompilerPass::ReplaceSplatCastsWithSwizzles);
    plan
}

/// Returns the ordered finalization pass plan for `Compiler::finalize(Program&)`.
pub fn program_finalize_plan(strict_es2_mode: bool) -> Vec<CompilerPass> {
    let mut plan = Vec::with_capacity(6);
    plan.push(CompilerPass::FindAndDeclareBuiltinFunctions);
    plan.push(CompilerPass::FindAndDeclareBuiltinVariables);
    plan.push(CompilerPass::FindAndDeclareBuiltinStructs);
    plan.push(CompilerPass::DoFinalizationChecks);
    if strict_es2_mode {
        plan.push(CompilerPass::ValidateIndexingForES2IfNoErrors);
    }
    plan.push(CompilerPass::CheckProgramStructureIfNoErrors);
    plan
}

/// Computes the 1-based line number matching `Position::line(std::string_view source)`.
pub fn compute_line_number(src: &[u8], has_source_ptr: bool, start_offset: i32) -> i32 {
    if start_offset == -1 || !has_source_ptr {
        return -1;
    }
    let offset = (start_offset.max(0) as usize).min(src.len());
    let mut line = 1i32;
    for &b in &src[..offset] {
        if b == b'\n' {
            line += 1;
        }
    }
    line
}

/// Formats a single compiler error with line number, source excerpt (100-char surrounding window
/// with `...` truncation and tab->4-space expansion), and `^`/`...` caret underline.
///
/// Exact byte-for-byte port of `Compiler::handleError(std::string_view msg, Position pos)`.
pub fn format_error_with_source_caret(
    msg: &[u8],
    src: &[u8],
    has_source_ptr: bool,
    pos_valid: bool,
    start_offset: i32,
    end_offset: i32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(msg.len() + 64);
    out.extend_from_slice(b"error: ");

    let mut print_location = false;
    if pos_valid {
        let line = compute_line_number(src, has_source_ptr, start_offset);
        print_location = start_offset < src.len() as i32;
        out.extend_from_slice(line.to_string().as_bytes());
        out.extend_from_slice(b": ");
    }
    out.extend_from_slice(msg);
    out.push(b'\n');

    if print_location && start_offset >= 0 {
        const MAX_SURROUNDING_CHARS: i32 = 100;

        // Find the beginning of the line.
        let mut line_start = start_offset;
        while line_start > 0 {
            if src[(line_start - 1) as usize] == b'\n' {
                break;
            }
            line_start -= 1;
        }

        // Don't show more than 100 characters before the error.
        let mut line_text: Vec<u8> = Vec::new();
        let mut caret_text: Vec<u8> = Vec::new();
        if (start_offset - line_start) > MAX_SURROUNDING_CHARS {
            line_start = start_offset - MAX_SURROUNDING_CHARS;
            line_text.extend_from_slice(b"...");
            caret_text.extend_from_slice(b"   ");
        }

        // Echo the line (at most 100 characters after end_offset).
        let mut line_suffix: &[u8] = b"...\n";
        let src_len = src.len() as i32;
        let mut line_stop = end_offset + MAX_SURROUNDING_CHARS;
        if line_stop >= src_len {
            line_stop = src_len - 1;
            line_suffix = b"\n";
        }
        let mut i = line_start;
        while i < line_stop {
            let c = src[i as usize];
            if c == b'\n' {
                line_suffix = b"\n";
                break;
            }
            match c {
                b'\t' => line_text.extend_from_slice(b"    "),
                0 => line_text.push(b' '),
                _ => line_text.push(c),
            }
            i += 1;
        }
        out.extend_from_slice(&line_text);
        out.extend_from_slice(line_suffix);

        // Print carets underneath pointing to [start_offset, end_offset).
        let mut j = line_start;
        while j < src_len {
            if j >= end_offset {
                break;
            }
            match src[j as usize] {
                b'\t' => {
                    if j >= start_offset {
                        caret_text.extend_from_slice(b"^^^^");
                    } else {
                        caret_text.extend_from_slice(b"    ");
                    }
                }
                b'\n' => {
                    if end_offset > j + 1 {
                        caret_text.extend_from_slice(b"...");
                    } else {
                        caret_text.push(b'^');
                    }
                    break;
                }
                _ => {
                    caret_text.push(if j >= start_offset { b'^' } else { b' ' });
                }
            }
            j += 1;
        }
        out.extend_from_slice(&caret_text);
        out.push(b'\n');
    }

    out
}

/// Exact port of `Compiler::writeErrorCount()`.
pub fn format_error_count(count: i32) -> String {
    if count == 0 {
        String::new()
    } else if count == 1 {
        "1 error\n".to_string()
    } else {
        format!("{count} errors\n")
    }
}
