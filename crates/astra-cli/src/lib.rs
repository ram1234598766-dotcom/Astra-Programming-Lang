//! Shared command pipeline for the Astra CLI.
use astra_diagnostics::{Diagnostic, SourceFile};
use astra_sema::{check, check_project};
use astra_syntax::ast::{Item, Module};
use astra_syntax::parse;
use astra_vm::{Vm, compile};
use std::collections::{BTreeMap, BTreeSet};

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
    let mut test_module = load_module(&parsed.module)?;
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
    let module = load_module(&parsed.module)?;
    let lowered = astra_ir::lower(&module);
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

const STD_PRELUDE: &str = include_str!("../stdlib/prelude.astra");
const STD_TEXT: &str = include_str!("../stdlib/text.astra");
const STD_CSV: &str = include_str!("../stdlib/csv.astra");
const STD_JSON: &str = include_str!("../stdlib/json.astra");
const STD_MATH: &str = include_str!("../stdlib/math.astra");

fn standard_module_source(name: &str) -> Option<&'static str> {
    match name {
        "std.prelude" => Some(STD_PRELUDE),
        "std.text" => Some(STD_TEXT),
        "std.csv" => Some(STD_CSV),
        "std.json" => Some(STD_JSON),
        "std.math" => Some(STD_MATH),
        _ => None,
    }
}

fn load_module(root: &Module) -> Result<Module, Vec<Diagnostic>> {
    let mut modules = BTreeMap::from([("main".to_owned(), root.clone())]);
    let mut imported = Vec::new();
    let mut seen = BTreeSet::new();

    for item in &root.items {
        let Item::Use(declaration) = item else {
            continue;
        };
        if declaration.python_library.is_some() || declaration.module_path.is_empty() {
            continue;
        }
        let module_name = declaration.module_path.join(".");
        if !module_name.starts_with("std.") {
            continue;
        }
        let Some(source) = standard_module_source(&module_name) else {
            return Err(vec![Diagnostic::error(
                "E4010",
                format!("unknown standard-library module '{module_name}'"),
                declaration.span,
            )]);
        };
        let default_alias = declaration.module_path.last().cloned().unwrap_or_default();
        let alias = declaration
            .alias
            .clone()
            .unwrap_or_else(|| default_alias.clone());
        if alias != default_alias {
            return Err(vec![Diagnostic::error(
                "E4011",
                "standard-library module aliases must use the module's final path segment",
                declaration.span,
            )]);
        }
        if !seen.insert(module_name.clone()) {
            continue;
        }
        let parsed = parse(source);
        if !parsed.diagnostics.is_empty() {
            return Err(parsed.diagnostics);
        }
        modules.insert(module_name.clone(), parsed.module.clone());
        imported.push((alias, parsed.module));
    }

    if imported.is_empty() {
        let checked = check(root);
        if checked.has_errors() {
            return Err(checked.diagnostics);
        }
        return Ok(root.clone());
    }

    let checked = check_project(&modules);
    let mut diagnostics = checked.diagnostics;
    for result in checked.modules.values() {
        if result.has_errors() {
            diagnostics.extend(result.diagnostics.clone());
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let mut combined = root.clone();
    combined.items.retain(|item| !matches!(item, Item::Use(_)));
    for (alias, mut module) in imported {
        for mut item in module.items.drain(..) {
            if let Item::Extern(declaration) = &mut item {
                declaration.span = root.span;
                for function in &mut declaration.functions {
                    function.name = format!("{alias}_{}", function.name);
                    function.span = root.span;
                }
            }
            combined.items.push(item);
        }
    }
    Ok(combined)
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

    #[test]
    fn standard_text_module_exports_every_intrinsic() {
        let std_text = parse(STD_TEXT);
        let app = parse("use std.text\nfn main() -> Bool { text.includes(\"Astra\", \"A\") }");
        assert!(
            std_text.diagnostics.is_empty(),
            "{:?}",
            std_text.diagnostics
        );
        assert!(matches!(
            std_text.module.items.first(),
            Some(Item::Extern(declaration)) if declaration.is_public
        ));
        let modules = BTreeMap::from([
            ("main".to_owned(), app.module),
            ("std.text".to_owned(), std_text.module),
        ]);
        let checked = check_project(&modules);
        assert!(
            !checked.modules["main"].has_errors(),
            "{:?}",
            checked.modules["main"].diagnostics
        );
    }
    #[test]
    fn prelude_output_requires_io_write_capability() {
        let source = "use std.prelude\npub fn main() { prelude.println(\"hello\") }";
        let Err(diagnostics) = prepare("stdlib-io.astra", source) else {
            panic!("prelude output must require io.write");
        };
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("io.write"))
        );
    }
    #[test]
    fn standard_text_module_is_importable_and_executes() {
        let source = "use std.text\nfn main() -> Str { text.trim(\"  Astra  \") }";
        let prepared = prepare("stdlib.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("Astra".to_owned())
        );
    }

    #[test]
    fn standard_csv_json_math_and_text_modules_work_together() {
        let source = r#"use std.csv
use std.json
use std.math
use std.text
fn main() -> Int {
    let rows = csv.parse("name,score\nAda,10\nGrace,20")
    let canonical_json = json.parse("[3,1,2]")
    let serialized_json = json.stringify(canonical_json)
    let joined = text.join(text.split("a,b,c", ","), ",")
    assert csv.stringify(rows) == "name,score\nAda,10\nGrace,20"
    assert text.includes(csv.stringify(rows), "Ada")
    assert json.is_valid(canonical_json)
    assert serialized_json == canonical_json
    assert canonical_json == "[3,1,2]"
    assert math.abs(-42) == 42
    assert math.min(4, 9) == 4
    assert math.max(4, 9) == 9
    assert math.clamp(12, 0, 10) == 10
    assert text.to_int("42") == 42
    assert text.from_int(42) == "42"
    assert text.len("hello") == 5
    assert joined == "a,b,c"
    0
}"#;
        let prepared = prepare("stdlib-data.astra", source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(0));
    }

    #[test]
    fn csv_round_trips_quoted_commas_and_embedded_newlines() {
        let source = r#"use std.csv
fn main() -> Str {
    let rows = csv.parse("name,notes\nAda,\"hello, world\"\nGrace,\"line1\nline2\"")
    csv.stringify(rows)
}"#;
        let prepared = prepare("csv.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("name,notes\nAda,\"hello, world\"\nGrace,\"line1\nline2\"".to_owned())
        );
    }

    #[test]
    fn malformed_csv_and_json_return_runtime_errors() {
        let csv_source = r#"use std.csv
fn main() -> Int { let rows = csv.parse("name,\"unterminated") 0 }"#;
        let csv = prepare("bad.csv.astra", csv_source).unwrap();
        assert!(
            csv.vm
                .run("main", vec![])
                .unwrap_err()
                .0
                .contains("unterminated")
        );

        let json_source = r#"use std.json
fn main() -> Str { json.parse("not-json") }"#;
        let json = prepare("bad.json.astra", json_source).unwrap();
        assert!(
            json.vm
                .run("main", vec![])
                .unwrap_err()
                .0
                .contains("could not parse JSON")
        );
    }

    #[test]
    fn stdlib_imports_are_available_inside_test_blocks() {
        let source = "use std.math\ntest \"absolute value\" { assert math.abs(-42) == 42 }";
        let prepared = prepare_tests("stdlib-tests.astra", source).unwrap();
        prepared.vm.run(&prepared.tests[0].1, vec![]).unwrap();
    }

    #[test]
    fn standard_module_calls_work_inside_closures() {
        let source = "use std.text\nfn main() -> Str { let trim = (value: Str) => text.trim(value)\n trim(\"  Astra  \") }";
        let prepared = prepare("stdlib-closure.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("Astra".to_owned())
        );
    }

    #[test]
    fn prelude_print_builtin_executes() {
        let source = "use std.prelude\nfn main() -> Int uses io.write { prelude.print(\"Astra output\")\n 0 }";
        let prepared = prepare("prelude.astra", source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(0));
    }
}
