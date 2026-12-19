//! Shared command pipeline for the Astra CLI.
use astra_diagnostics::{Diagnostic, SourceFile};
use astra_syntax::parse;
use astra_vm::{Vm, compile};

pub struct PreparedProgram {
    pub vm: Vm,
    pub ir: astra_ir::Program,
    pub source: SourceFile,
}

/// A VM-ready set of named source test blocks.
pub struct PreparedTests {
    pub vm: Vm,
    pub tests: Vec<(String, String)>,
    pub source: SourceFile,
}

/// Parse and type-check a module, then compile each `test` block as an isolated VM function.
///
/// # Errors
/// Returns front-end, semantic, or IR diagnostics before any test is executed.
pub fn prepare_tests(source_name: &str, source: &str) -> Result<PreparedTests, Vec<Diagnostic>> {
    let parsed = parse(source);
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics);
    }
    let checked = astra_sema::check(&parsed.module);
    if checked.has_errors() {
        return Err(checked.diagnostics);
    }

    let mut test_module = parsed.module.clone();
    let mut tests = Vec::new();
    for item in &mut test_module.items {
        if let astra_syntax::ast::Item::Test(test) = item {
            let index = tests.len();
            let function_name = format!("__astra_test_{index}");
            tests.push((test.label.clone(), function_name.clone()));
            *item = astra_syntax::ast::Item::Function(astra_syntax::ast::Function {
                is_public: false,
                name: function_name,
                generics: Vec::new(),
                parameters: Vec::new(),
                return_type: None,
                uses: Vec::new(),
                body: test.body.clone(),
                span: test.span,
            });
        }
    }

    let lowered = astra_ir::lower(&test_module);
    if !lowered.diagnostics.is_empty() {
        return Err(lowered.diagnostics);
    }
    Ok(PreparedTests {
        vm: Vm::new(compile(&lowered.program)),
        tests,
        source: SourceFile::new(source_name, source),
    })
}

/// Parse, type-check, lower, and compile a source module for VM execution.
///
/// # Errors
/// Returns all front-end, semantic, or IR-lowering diagnostics that prevent execution.
pub fn prepare(source_name: &str, source: &str) -> Result<PreparedProgram, Vec<Diagnostic>> {
    let parsed = parse(source);
    let mut diagnostics = parsed.diagnostics;
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    let checked = astra_sema::check(&parsed.module);
    if checked.has_errors() {
        return Err(checked.diagnostics);
    }
    let lowered = astra_ir::lower(&parsed.module);
    diagnostics.extend(lowered.diagnostics);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    let ir = lowered.program;
    let vm = Vm::new(compile(&ir));
    Ok(PreparedProgram {
        vm,
        ir,
        source: SourceFile::new(source_name, source),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_vm::Value;

    #[test]
    fn complete_pipeline_runs_a_proof_program() {
        let prepared = prepare("proof.astra", "fn main() -> Int { let x = 40\n x + 2 }").unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn semantic_errors_stop_before_vm_execution() {
        let result = prepare("bad.astra", "fn main() -> Int { true + 1 }");
        assert!(result.is_err());
    }

    #[test]
    fn test_blocks_compile_and_execute_independently() {
        let source = "fn add(a: Int, b: Int) -> Int { a + b }\ntest \"addition\" { assert add(20, 22) == 42 }\ntest \"boolean\" { assert true }";
        let prepared = prepare_tests("tests.astra", source).unwrap();
        assert_eq!(prepared.tests.len(), 2);
        for (_, function) in &prepared.tests {
            prepared.vm.run(function, vec![]).unwrap();
        }
    }

    #[test]
    fn test_block_compilation_preserves_assertion_failures() {
        let source = "test \"failing assertion\" { assert false }";
        let prepared = prepare_tests("tests.astra", source).unwrap();
        let error = prepared.vm.run(&prepared.tests[0].1, vec![]).unwrap_err();
        assert_eq!(error.0, "assertion failed");
    }
}
