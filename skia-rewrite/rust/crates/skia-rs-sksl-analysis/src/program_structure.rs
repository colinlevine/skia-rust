//! Call-graph cycle and max-call-depth checking (`SkSLCheckProgramStructure.cpp`).

use crate::types::PROGRAM_STACK_DEPTH_LIMIT;

/// A function node in the program call graph.
#[derive(Clone, Debug)]
pub struct CallGraphFunction<'a> {
    pub description: &'a str,
    /// Callee function indices in exact preorder (`ProgramVisitor::visitExpression` order).
    pub callees: &'a [u32],
}

/// An error emitted by `check_program_structure`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStructureError {
    /// Index into the `functions` slice whose `FunctionDefinition::fPosition` should be reported.
    pub func_index: u32,
    pub message: String,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum FunctionState {
    Unvisited,
    Visiting,
    Visited,
}

/// Exact port of `SkSL::Analysis::CheckProgramStructure`.
///
/// `owned_root_indices` are the indices into `functions` corresponding to
/// `FunctionDefinition` elements in `program.fOwnedElements` in declaration order.
pub fn check_program_structure(
    functions: &[CallGraphFunction<'_>],
    owned_root_indices: &[u32],
) -> Vec<ProgramStructureError> {
    struct Dfs<'a> {
        functions: &'a [CallGraphFunction<'a>],
        states: Vec<FunctionState>,
        stack: Vec<u32>,
        errors: Vec<ProgramStructureError>,
    }

    impl<'a> Dfs<'a> {
        fn visit_function(&mut self, func_idx: u32) -> bool {
            let idx = func_idx as usize;
            if idx >= self.functions.len() {
                return false;
            }
            match self.states[idx] {
                FunctionState::Visiting => {
                    // Found a cycle: unwind stack in reverse up to and including `func_idx`.
                    let mut msg = format!("\n\t{}", self.functions[idx].description);
                    for &stack_idx in self.stack.iter().rev() {
                        msg = format!("\n\t{}{}", self.functions[stack_idx as usize].description, msg);
                        if stack_idx == func_idx {
                            break;
                        }
                    }
                    let full_msg =
                        format!("potential recursion (function call cycle) not allowed:{}", msg);
                    self.errors.push(ProgramStructureError {
                        func_index: func_idx,
                        message: full_msg,
                    });
                    self.states[idx] = FunctionState::Visited;
                    return true;
                }
                FunctionState::Visited => {
                    return false;
                }
                FunctionState::Unvisited => {}
            }

            if self.stack.len() >= PROGRAM_STACK_DEPTH_LIMIT {
                let mut msg = String::from("exceeded max function call depth:");
                for &stack_idx in &self.stack {
                    msg.push_str("\n\t");
                    msg.push_str(self.functions[stack_idx as usize].description);
                }
                msg.push_str("\n\t");
                msg.push_str(self.functions[idx].description);
                self.errors.push(ProgramStructureError {
                    func_index: func_idx,
                    message: msg,
                });
                self.states[idx] = FunctionState::Visited;
                return true;
            }

            self.states[idx] = FunctionState::Visiting;
            self.stack.push(func_idx);

            let mut early_exit = false;
            for &callee in self.functions[idx].callees {
                if self.visit_function(callee) {
                    early_exit = true;
                    break;
                }
            }

            self.states[idx] = FunctionState::Visited;
            self.stack.pop();
            early_exit
        }
    }

    let mut dfs = Dfs {
        functions,
        states: vec![FunctionState::Unvisited; functions.len()],
        stack: Vec::new(),
        errors: Vec::new(),
    };

    for &root_idx in owned_root_indices {
        dfs.visit_function(root_idx);
    }

    dfs.errors
}
