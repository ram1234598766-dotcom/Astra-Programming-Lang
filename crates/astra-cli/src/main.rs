use astra_cli::{prepare, prepare_tests};
use astra_vm::{MapKey, Value};
use std::{
    env, fs,
    io::{self, Write},
    process,
};

fn main() {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        usage();
        process::exit(2);
    };
    if command == "package" {
        run_package_command(args);
        return;
    }
    if command == "repl" {
        if has_extra_argument(args) {
            usage();
            process::exit(2);
        }
        run_repl();
        return;
    }
    let Some(path) = args.next() else {
        usage();
        process::exit(2);
    };
    if !["check", "run", "test", "build"].contains(&command.as_str()) {
        usage();
        process::exit(2);
    }
    run_file_command(&command, &path, args);
}

fn run_file_command(command: &str, path: &str, args: impl Iterator<Item = String>) {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("astra: cannot read {path}: {error}");
            process::exit(2);
        }
    };
    if command == "test" {
        run_test_command(path, &source, args);
        return;
    }
    if command == "build" && !cfg!(feature = "native") {
        eprintln!("native backend is not enabled; rebuild Astra with --features astra-cli/native");
        process::exit(2);
    }
    let prepared = match prepare(path, &source) {
        Ok(program) => program,
        Err(diagnostics) => {
            print_diagnostics(path, &source, diagnostics);
            process::exit(1);
        }
    };
    if command == "build" {
        #[cfg(feature = "native")]
        {
            build_native_ir(path, &source, args, &prepared.ir);
            return;
        }
        #[cfg(not(feature = "native"))]
        unreachable!("the native feature check exits before code generation");
    }
    if command == "check" {
        if has_extra_argument(args) {
            usage();
            process::exit(2);
        }
        println!("checked {path}");
        return;
    }
    run_vm_command(path, &source, &prepared.vm, args);
}

fn run_test_command(path: &str, source: &str, mut args: impl Iterator<Item = String>) {
    let filter = args.next();
    if has_extra_argument(args) {
        usage();
        process::exit(2);
    }
    let prepared = match prepare_tests(path, source) {
        Ok(program) => program,
        Err(diagnostics) => {
            print_diagnostics(path, source, diagnostics);
            process::exit(1);
        }
    };
    let selected = prepared
        .tests
        .iter()
        .filter(|(label, _)| test_matches(label, filter.as_deref()))
        .collect::<Vec<_>>();
    let mut failures = 0;
    for (label, function) in &selected {
        match prepared.vm.run(function, vec![]) {
            Ok(_) => println!("PASS {label}"),
            Err(error) => {
                failures += 1;
                eprintln!("FAIL {label}:");
                print_runtime_error(path, source, &error);
            }
        }
    }
    println!(
        "{} tests, {} passed, {} failed",
        selected.len(),
        selected.len() - failures,
        failures
    );
    if failures > 0 {
        process::exit(1);
    }
}

fn run_vm_command(
    path: &str,
    source: &str,
    vm: &astra_vm::Vm,
    mut args: impl Iterator<Item = String>,
) {
    let function = args.next().unwrap_or_else(|| "main".into());
    if has_extra_argument(args) {
        usage();
        process::exit(2);
    }
    match vm.run(&function, vec![]) {
        Ok(Value::Fallible(Err(error))) => {
            eprintln!("unhandled fallible error: {error}");
            process::exit(1);
        }
        Ok(value) => print_value(value),
        Err(error) => {
            print_runtime_error(path, source, &error);
            process::exit(1);
        }
    }
}

#[cfg(feature = "native")]
fn build_native_ir(
    path: &str,
    source: &str,
    mut args: impl Iterator<Item = String>,
    ir: &astra_ir::Program,
) {
    let output = args.next().unwrap_or_else(|| {
        std::path::Path::new(path)
            .with_extension("ll")
            .display()
            .to_string()
    });
    if has_extra_argument(args) {
        usage();
        process::exit(2);
    }
    let output_path = std::path::Path::new(&output);
    let is_object = matches!(
        output_path.extension().and_then(std::ffi::OsStr::to_str),
        Some("o" | "obj")
    );
    let result = if is_object {
        astra_llvm::emit_object_with_source(ir, output_path, path, source)
            .map(|()| format!("wrote native object to {output}"))
    } else {
        astra_llvm::emit_ir_with_source(ir, path, source).and_then(|llvm_ir| {
            fs::write(&output, llvm_ir)
                .map_err(|error| {
                    astra_llvm::CodegenError::Llvm(format!("cannot write {output}: {error}"))
                })
                .map(|()| format!("wrote LLVM IR to {output}"))
        })
    };
    match result {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("astra: native code generation failed: {error}");
            process::exit(1);
        }
    }
}
#[allow(clippy::too_many_lines)]
fn run_repl() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut declarations = String::new();
    let mut pending = String::new();
    let mut counter = 0_u64;
    println!("Astra 0.1 REPL — :help for commands, :quit to exit");
    loop {
        if pending.is_empty() {
            print!("astra> ");
        } else {
            print!("....> ");
        }
        if stdout.flush().is_err() {
            break;
        }
        let mut line = String::new();
        match stdin.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if pending.is_empty() {
            let command = line.trim();
            if command.is_empty() {
                continue;
            }
            if command == ":quit" || command == ":q" {
                break;
            }
            if command == ":reset" || command == ":r" {
                reset_repl_state(&mut declarations, &mut counter);
                println!("REPL state reset");
                continue;
            }
            if command == ":help" {
                println!(
                    "Enter an expression to evaluate it.\nEnter a function declaration to keep it for later expressions.\n:call <function>    invoke a retained zero-argument function and display its result\n:type <expression>  show the result type for supported VM values\n:help               show this help\n:reset              clear retained function declarations\n:quit               exit the REPL\nNote: local variables do not persist between prompts. Multiline expressions and declarations are supported."
                );
                continue;
            }
            if let Some(function) = command.strip_prefix(":call ") {
                let function = function.trim();
                if function.is_empty() {
                    eprintln!("usage: :call <function>");
                } else if declarations.trim().is_empty() {
                    eprintln!("no retained function declarations");
                } else {
                    match prepare("<repl>", &declarations) {
                        Ok(program) => match program.vm.run(function, vec![]) {
                            Ok(value) => print_value(value),
                            Err(error) => print_runtime_error(
                                program.source.name(),
                                program.source.text(),
                                &error,
                            ),
                        },
                        Err(diagnostics) => print_diagnostics("<repl>", &declarations, diagnostics),
                    }
                }
                continue;
            }
        }
        pending.push_str(&line);
        if open_delimiter_count(&pending) > 0 {
            continue;
        }
        let input = pending.trim();
        if input.is_empty() {
            pending.clear();
            continue;
        }
        if let Some(expression) = input.strip_prefix(":type ") {
            match prepare_expression(&declarations, "__astra_repl_type", expression) {
                Ok((_, inferred)) => println!("{inferred}"),
                Err((source, diagnostics)) => print_diagnostics("<repl>", &source, diagnostics),
            }
        } else if input.starts_with("fn ") || input.starts_with("pub fn ") {
            let candidate =
                format!("{declarations}\n{input}\nfn __astra_repl_probe() -> Int {{ 0 }}");
            match prepare("<repl>", &candidate) {
                Ok(_) => {
                    declarations.push_str(input);
                    declarations.push('\n');
                    println!("definition accepted");
                }
                Err(diagnostics) => print_diagnostics("<repl>", &candidate, diagnostics),
            }
        } else {
            let function = format!("__astra_repl_{counter}");
            counter = counter.saturating_add(1);
            match prepare_expression(&declarations, &function, input) {
                Ok((program, _)) => match program.vm.run(&function, vec![]) {
                    Ok(value) => print_value(value),
                    Err(error) => {
                        print_runtime_error(program.source.name(), program.source.text(), &error);
                    }
                },
                Err((source, diagnostics)) => print_diagnostics("<repl>", &source, diagnostics),
            }
        }
        pending.clear();
    }
    println!("Goodbye.");
}

fn reset_repl_state(declarations: &mut String, counter: &mut u64) {
    declarations.clear();
    *counter = 0;
}

fn open_delimiter_count(source: &str) -> usize {
    let characters = source.chars().collect::<Vec<_>>();
    let mut stack = Vec::new();
    let mut quote: Option<(char, bool, bool)> = None;
    let mut escaped = false;
    let mut comment = false;
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if comment {
            if character == '\n' {
                comment = false;
            }
            index += 1;
            continue;
        }
        if let Some((delimiter, triple, raw)) = quote {
            if triple {
                if character == delimiter
                    && characters.get(index + 1) == Some(&delimiter)
                    && characters.get(index + 2) == Some(&delimiter)
                {
                    quote = None;
                    index += 3;
                    continue;
                }
            } else if escaped {
                escaped = false;
            } else if !raw && character == '\\' {
                escaped = true;
            } else if character == delimiter {
                quote = None;
            }
            index += 1;
            continue;
        }
        match character {
            '#' => comment = true,
            '\'' => quote = Some((character, false, false)),
            '"' => {
                let triple = characters.get(index + 1) == Some(&'"')
                    && characters.get(index + 2) == Some(&'"');
                let raw = index > 0 && characters[index - 1] == 'r';
                quote = Some((character, triple, raw));
                index += if triple { 3 } else { 1 };
                continue;
            }
            '(' | '[' | '{' => stack.push(character),
            ')' if stack.last() == Some(&'(') => {
                stack.pop();
            }
            ']' if stack.last() == Some(&'[') => {
                stack.pop();
            }
            '}' if stack.last() == Some(&'{') => {
                stack.pop();
            }
            _ => {}
        }
        index += 1;
    }
    stack.len() + usize::from(quote.is_some())
}

fn prepare_expression(
    declarations: &str,
    function: &str,
    expression: &str,
) -> Result<(astra_cli::PreparedProgram, String), (String, Vec<astra_diagnostics::Diagnostic>)> {
    // The current executable IR requires an explicit function result type. Probe the
    // supported result types in order; the first fully checked/lowerable candidate is
    // the expression's type. This keeps REPL inference aligned with the VM subset.
    const CANDIDATES: &[&str] = &[
        "Int",
        "Float",
        "Bool",
        "Str",
        "List<Int>",
        "List<Float>",
        "List<Bool>",
        "List<Str>",
        "List<List<Int>>",
        "Map<Int, Int>",
        "Map<Int, Str>",
        "Map<Str, Int>",
        "Map<Str, Str>",
        "Map<Bool, Int>",
        "(Int, Int)",
        "(Int, Str)",
        "(Str, Int)",
        "(Bool, Bool)",
        "(Int, Int, Int)",
    ];
    let mut last_error = None;
    for inferred_type in CANDIDATES {
        let source =
            format!("{declarations}\nfn {function}() -> {inferred_type} {{ {expression} }}");
        match prepare("<repl>", &source) {
            Ok(program) => return Ok((program, (*inferred_type).to_owned())),
            Err(diagnostics) => last_error = Some((source, diagnostics)),
        }
    }
    Err(last_error.expect("the REPL type candidate list is non-empty"))
}

fn print_runtime_error(name: &str, source: &str, error: &astra_vm::VmError) {
    let file = astra_diagnostics::SourceFile::new(name, source);
    eprintln!("runtime error: {}", error.0);
    if let Some(span) = error.1 {
        let (line, column) = file.line_column(span.start);
        eprintln!(" --> {}:{line}:{column}", file.name());
    }
    if !error.2.is_empty() {
        eprintln!(" call stack:");
        for frame in error.2.iter().rev() {
            if let Some(span) = frame.span {
                let (line, column) = file.line_column(span.start);
                eprintln!("  at {} ({}:{line}:{column})", frame.function, file.name());
            } else {
                eprintln!("  at {}", frame.function);
            }
        }
    }
}

fn print_diagnostics(name: &str, source: &str, diagnostics: Vec<astra_diagnostics::Diagnostic>) {
    let file = astra_diagnostics::SourceFile::new(name, source);
    for diagnostic in diagnostics {
        eprint!("{}", diagnostic.render(&file));
    }
}

fn print_value(value: Value) {
    match value {
        Value::Unit => println!("()"),
        Value::Int(v) => println!("{v}"),
        Value::Float(v) => println!("{v}"),
        Value::Bool(v) => println!("{v}"),
        Value::Str(v) => println!("{v}"),
        Value::Error(v) => println!("Error({v})"),
        Value::Fallible(Ok(value)) => println!("Ok({})", value_string(*value)),
        Value::Fallible(Err(error)) => println!("Err({error})"),
        Value::Optional(None) => println!("None"),
        Value::Optional(Some(value)) => println!("Some({})", value_string(*value)),
        Value::Enum {
            enum_name,
            variant,
            payload,
        } => {
            if payload.is_empty() {
                println!("{enum_name}.{variant}");
            } else {
                println!(
                    "{enum_name}.{variant}({})",
                    payload
                        .iter()
                        .cloned()
                        .map(value_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
        Value::Record {
            record_name,
            fields,
        } => {
            println!(
                "{}",
                value_string(Value::Record {
                    record_name,
                    fields
                })
            );
        }
        Value::List(values) => println!("{}", value_string(Value::List(values))),
        Value::Map(values) => println!("{}", value_string(Value::Map(values))),
        Value::Set(values) => println!("{}", value_string(Value::Set(values))),
        Value::Tuple(values) => println!("{}", value_string(Value::Tuple(values))),
        Value::Shared(handle) => println!("Shared({handle:?})"),
        Value::Weak(handle) => println!("Weak({handle:?})"),
        Value::Closure(_) => println!("<closure>"),
    }
}

fn value_string(value: Value) -> String {
    match value {
        Value::Unit => "()".into(),
        Value::Int(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Bool(v) => v.to_string(),
        Value::Str(v) => format!("\"{v}\""),
        Value::Error(v) => format!("Error(\"{v}\")"),
        Value::Fallible(Ok(value)) => format!("Ok({})", value_string(*value)),
        Value::Fallible(Err(error)) => format!("Err(\"{error}\")"),
        Value::Optional(None) => "None".into(),
        Value::Optional(Some(value)) => format!("Some({})", value_string(*value)),
        Value::Enum {
            enum_name,
            variant,
            payload,
        } => {
            if payload.is_empty() {
                format!("{enum_name}.{variant}")
            } else {
                format!(
                    "{enum_name}.{variant}({})",
                    payload
                        .iter()
                        .cloned()
                        .map(value_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Value::Record {
            record_name,
            fields,
        } => format!(
            "{}({})",
            record_name,
            fields
                .iter()
                .cloned()
                .map(value_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::List(values) => format!(
            "[{}]",
            values
                .iter()
                .cloned()
                .map(value_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Map(values) => format!(
            "[{}]",
            values
                .iter()
                .map(|(key, value)| format!(
                    "{}: {}",
                    map_key_string(key.clone()),
                    value_string(value.clone())
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Set(values) => format!(
            "Set({})",
            values
                .iter()
                .cloned()
                .map(map_key_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Tuple(values) => format!(
            "({})",
            values
                .iter()
                .cloned()
                .map(value_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Shared(handle) => format!("Shared({handle:?})"),
        Value::Weak(handle) => format!("Weak({handle:?})"),
        Value::Closure(_) => "<closure>".into(),
    }
}

fn map_key_string(key: MapKey) -> String {
    match key {
        MapKey::Int(value) => value.to_string(),
        MapKey::Bool(value) => value.to_string(),
        MapKey::Str(value) => format!("\"{value}\""),
    }
}

fn test_matches(label: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|needle| label.contains(needle))
}

fn has_extra_argument(mut args: impl Iterator<Item = String>) -> bool {
    args.next().is_some()
}

fn usage() {
    eprintln!(
        "Astra 0.1 - interpreter-first compiler prototype\n\nUSAGE:\n  astra check <file.astra>\n  astra run <file.astra> [function]\n  astra test <file.astra> [filter]\n  astra build <file.astra> [output.ll|output.o] (requires astra-cli/native)\n  astra repl\n  astra package validate [astra.toml]\n  astra package resolve [astra.toml]
  astra package add <alias> <git-url> <version> [astra.toml]
  astra package remove <alias> [astra.toml]
  astra package update [astra.toml]\n  astra package tree [astra.lock]\n  astra package audit [astra.lock]\n  astra package install --locked [--offline] [astra.lock]"
    );
}
fn preserve_package_approvals(current: &mut astra_pkg::Lockfile, previous: &astra_pkg::Lockfile) {
    for package in &mut current.packages {
        if let Some(old) = previous.packages.iter().find(|old| {
            old.alias == package.alias
                && old.name == package.name
                && old.version == package.version
                && old.source == package.source
                && old.tag == package.tag
                && old.commit == package.commit
                && old.tree_sha256 == package.tree_sha256
        }) {
            package.approved_capabilities = old
                .approved_capabilities
                .intersection(&package.required_capabilities)
                .cloned()
                .collect();
        }
    }
}
#[allow(clippy::too_many_lines)]
fn run_package_command(args: impl Iterator<Item = String>) {
    let mut args = args;
    let Some(action) = args.next() else {
        package_usage();
        process::exit(2);
    };
    if matches!(action.as_str(), "add" | "remove" | "update") {
        run_package_edit_command(&action, args);
        return;
    }
    let default_path = match action.as_str() {
        "validate" | "resolve" => "astra.toml",
        "tree" | "audit" | "install" => "astra.lock",
        _ => {
            package_usage();
            process::exit(2);
        }
    };
    let mut path = None;
    let mut locked = false;
    let mut offline = false;
    for argument in args {
        match argument.as_str() {
            "--locked" => locked = true,
            "--offline" => offline = true,
            _ if argument.starts_with('-') => {
                package_usage();
                process::exit(2);
            }
            _ if path.is_none() => path = Some(argument),
            _ => {
                package_usage();
                process::exit(2);
            }
        }
    }
    if (action == "install" && !locked) || (action != "install" && (locked || offline)) {
        package_usage();
        process::exit(2);
    }
    let path = path.unwrap_or_else(|| default_path.to_owned());
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("astra package: cannot read {path}: {error}");
            process::exit(2);
        }
    };
    match action.as_str() {
        "resolve" => {
            let manifest = match astra_pkg::Manifest::parse(&source) {
                Ok(manifest) => manifest,
                Err(error) => {
                    eprintln!("astra package: {error}");
                    process::exit(1);
                }
            };
            let project_root = std::path::Path::new(&path)
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            let temp_root = project_root.join(".astra/tmp/resolve");
            let mut catalog = astra_pkg::GitPackageCatalog::new(temp_root);
            let mut lock = match astra_pkg::resolve_graph(
                &manifest,
                &mut catalog,
                &std::collections::BTreeMap::new(),
            ) {
                Ok(lock) => lock,
                Err(error) => {
                    eprintln!("astra package: {error}");
                    process::exit(1);
                }
            };
            let lock_path = project_root.join("astra.lock");
            if let Ok(previous_source) = fs::read_to_string(&lock_path) {
                if let Ok(previous_lock) = astra_pkg::Lockfile::parse(&previous_source) {
                    preserve_package_approvals(&mut lock, &previous_lock);
                }
            }
            let mut unapproved = Vec::new();
            for package in &mut lock.packages {
                for capability in &package.required_capabilities {
                    if package.approved_capabilities.contains(capability) {
                        continue;
                    }
                    print!(
                        "Approve capability '{capability}' required by package '{}' v{}? [y/N]: ",
                        package.alias, package.version
                    );
                    if io::stdout().flush().is_err() {
                        eprintln!("astra package: cannot flush capability approval prompt");
                        process::exit(1);
                    }
                    let mut answer = String::new();
                    if io::stdin().read_line(&mut answer).is_ok()
                        && answer.trim().eq_ignore_ascii_case("y")
                    {
                        package.approved_capabilities.insert(capability.clone());
                    } else {
                        unapproved.push(format!("{}: {capability}", package.alias));
                    }
                }
            }
            let serialized = match lock.to_toml() {
                Ok(serialized) => serialized,
                Err(error) => {
                    eprintln!("astra package: {error}");
                    process::exit(1);
                }
            };
            let lock_path = project_root.join("astra.lock");
            if let Ok(metadata) = fs::symlink_metadata(&lock_path) {
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    eprintln!("astra package: refusing to replace a non-regular lockfile path");
                    process::exit(1);
                }
            }
            let temp_path = project_root.join(format!(".astra.lock.{}.tmp", process::id()));
            let write_result = (|| -> io::Result<()> {
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temp_path)?;
                file.write_all(serialized.as_bytes())?;
                file.sync_all()?;
                fs::rename(&temp_path, &lock_path)?;
                Ok(())
            })();
            if let Err(error) = write_result {
                let _ = fs::remove_file(&temp_path);
                eprintln!(
                    "astra package: cannot write {}: {error}",
                    lock_path.display()
                );
                process::exit(1);
            }
            println!(
                "resolved {} package(s); wrote {}",
                lock.packages.len(),
                lock_path.display()
            );
            if unapproved.is_empty() {
                println!("all required package capabilities explicitly approved");
            } else {
                println!(
                    "{} capability approval(s) still required:",
                    unapproved.len()
                );
                for requirement in unapproved {
                    println!("  {requirement}");
                }
                println!(
                    "review with `astra package audit` and rerun `astra package resolve` to approve"
                );
            }
        }
        "validate" => match astra_pkg::Manifest::parse(&source) {
            Ok(manifest) => {
                println!(
                    "valid package {} v{}",
                    manifest.package.name, manifest.package.version
                );
                println!("{} direct dependencies", manifest.dependencies.len());
                for (alias, dependency) in manifest.dependencies {
                    println!(
                        "  {alias} -> {} ({})",
                        dependency.package.as_deref().unwrap_or(alias.as_str()),
                        dependency.version
                    );
                }
                if manifest.package.capabilities.required.is_empty() {
                    println!("no host capabilities requested");
                } else {
                    println!(
                        "required capabilities: {}",
                        manifest.package.capabilities.required.join(", ")
                    );
                }
            }
            Err(error) => {
                eprintln!("astra package: {error}");
                process::exit(1);
            }
        },
        "tree" => match astra_pkg::Lockfile::parse(&source) {
            Ok(lock) => {
                println!("Astra dependency lock (schema {})", lock.lock_version);
                for package in lock.packages {
                    println!("{} v{} [{}]", package.alias, package.version, package.name);
                    for (alias, target_alias) in package.dependencies {
                        println!("  -> {alias} resolves to {target_alias}");
                    }
                }
            }
            Err(error) => {
                eprintln!("astra package: {error}");
                process::exit(1);
            }
        },
        "audit" => match astra_pkg::Lockfile::parse(&source) {
            Ok(lock) => {
                let mut unapproved = 0_usize;
                for package in lock.packages {
                    println!("{} v{} ({})", package.alias, package.version, package.name);
                    for capability in &package.required_capabilities {
                        if package.approved_capabilities.contains(capability) {
                            println!("  approved: {capability}");
                        } else {
                            unapproved += 1;
                            println!("  approval required: {capability}");
                        }
                    }
                    if package
                        .approved_capabilities
                        .iter()
                        .any(|capability| !package.required_capabilities.contains(capability))
                    {
                        eprintln!(
                            "  warning: lockfile contains approval for a capability not currently declared by this package"
                        );
                    }
                }
                println!("capability audit: {unapproved} unapproved requirement(s)");
                if unapproved > 0 {
                    process::exit(1);
                }
            }
            Err(error) => {
                eprintln!("astra package: {error}");
                process::exit(1);
            }
        },
        "install" => match astra_pkg::Lockfile::parse(&source) {
            Ok(lock) => {
                let project_root = std::path::Path::new(&path)
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                match astra_pkg::install_locked_packages(&lock, project_root, offline) {
                    Ok(report) => println!(
                        "installed {} locked package(s): {} newly installed, {} already present, {} cache hit(s), {} fetched",
                        report.packages,
                        report.installed,
                        report.already_installed,
                        report.cache_hits,
                        report.fetched
                    ),
                    Err(error) => {
                        eprintln!("astra package: {error}");
                        process::exit(1);
                    }
                }
            }
            Err(error) => {
                eprintln!("astra package: {error}");
                process::exit(1);
            }
        },
        _ => unreachable!("action was validated above"),
    }
}

#[allow(clippy::too_many_lines)]
fn run_package_edit_command(action: &str, mut args: impl Iterator<Item = String>) {
    let mut values = args.by_ref().collect::<Vec<_>>();
    let default_manifest = "astra.toml".to_owned();
    let manifest_path = match action {
        "add" => {
            if values.len() < 3 || values.len() > 4 {
                package_usage();
                process::exit(2);
            }
            if values.len() == 4 {
                values.pop().unwrap()
            } else {
                default_manifest
            }
        }
        "remove" => {
            if values.is_empty() || values.len() > 2 {
                package_usage();
                process::exit(2);
            }
            if values.len() == 2 {
                values.pop().unwrap()
            } else {
                default_manifest
            }
        }
        "update" => {
            if values.len() > 1 {
                package_usage();
                process::exit(2);
            }
            values.pop().unwrap_or(default_manifest)
        }
        _ => unreachable!(),
    };
    if action == "update" {
        if !run_package_resolve_child(&manifest_path) {
            process::exit(1);
        }
        return;
    }

    let original = match fs::read_to_string(&manifest_path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("astra package: cannot read {manifest_path}: {error}");
            process::exit(2);
        }
    };
    let mut document = match original.parse::<toml_edit::DocumentMut>() {
        Ok(document) => document,
        Err(error) => {
            eprintln!("astra package: invalid manifest TOML: {error}");
            process::exit(1);
        }
    };
    match action {
        "add" => {
            let alias = &values[0];
            let source = match astra_pkg::validate_git_source(&values[1]) {
                Ok(source) => source,
                Err(error) => {
                    eprintln!("astra package: {error}");
                    process::exit(1);
                }
            };
            let source = if values[1].starts_with("github:") {
                values[1].clone()
            } else {
                source
            };
            let requirement = &values[2];
            if let Err(error) = semver::VersionReq::parse(requirement) {
                eprintln!("astra package: invalid version requirement: {error}");
                process::exit(1);
            }
            let dependencies = document
                .as_table_mut()
                .entry("dependencies")
                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            let Some(table) = dependencies.as_table_mut() else {
                eprintln!("astra package: [dependencies] must be a TOML table");
                process::exit(1);
            };
            if table.contains_key(alias) {
                eprintln!("astra package: dependency alias '{alias}' already exists");
                process::exit(1);
            }
            let mut dependency = toml_edit::InlineTable::new();
            dependency.insert("git", toml_edit::Value::from(source));
            dependency.insert("version", toml_edit::Value::from(requirement.clone()));
            table.insert(
                alias,
                toml_edit::Item::Value(toml_edit::Value::InlineTable(dependency)),
            );
        }
        "remove" => {
            let alias = &values[0];
            let Some(table) = document
                .get_mut("dependencies")
                .and_then(toml_edit::Item::as_table_mut)
            else {
                eprintln!("astra package: manifest has no [dependencies] table");
                process::exit(1);
            };
            if table.remove(alias).is_none() {
                eprintln!("astra package: dependency alias '{alias}' does not exist");
                process::exit(1);
            }
        }
        _ => unreachable!(),
    }
    let updated = document.to_string();
    if let Err(error) = astra_pkg::Manifest::parse(&updated) {
        eprintln!("astra package: {error}");
        process::exit(1);
    }
    if let Err(error) =
        write_package_file_atomically(std::path::Path::new(&manifest_path), updated.as_bytes())
    {
        eprintln!("astra package: cannot update {manifest_path}: {error}");
        process::exit(1);
    }
    if !run_package_resolve_child(&manifest_path) {
        if let Err(error) =
            write_package_file_atomically(std::path::Path::new(&manifest_path), original.as_bytes())
        {
            eprintln!(
                "astra package: resolution failed and manifest rollback also failed: {error}"
            );
        } else {
            eprintln!("astra package: resolution failed; manifest change was rolled back");
        }
        process::exit(1);
    }
}

fn run_package_resolve_child(manifest_path: &str) -> bool {
    match std::env::current_exe().and_then(|executable| {
        std::process::Command::new(executable)
            .args(["package", "resolve", manifest_path])
            .status()
    }) {
        Ok(status) => status.success(),
        Err(error) => {
            eprintln!("astra package: cannot start resolver: {error}");
            false
        }
    }
}

fn write_package_file_atomically(path: &std::path::Path, contents: &[u8]) -> io::Result<()> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing to replace a non-regular file",
            ));
        }
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?
        .to_string_lossy();
    let temporary = parent.join(format!(".{name}.{}.tmp", process::id()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
fn package_usage() {
    eprintln!(
        "USAGE:\n  astra package validate [astra.toml]\n  astra package resolve [astra.toml]
  astra package add <alias> <git-url> <version> [astra.toml]
  astra package remove <alias> [astra.toml]
  astra package update [astra.toml]\n  astra package tree [astra.lock]\n  astra package audit [astra.lock]\n  astra package install --locked [--offline] [astra.lock]"
    );
}
#[cfg(test)]
mod repl_tests {
    use super::*;

    #[test]
    fn package_approvals_survive_only_for_identical_artifacts_and_declared_capabilities() {
        let required = std::collections::BTreeSet::from([
            "files.read".to_owned(),
            "network.connect".to_owned(),
        ]);
        let package = astra_pkg::LockedPackage {
            name: "text-kit".into(),
            alias: "text".into(),
            version: "1.2.3".into(),
            source: "https://github.com/example/text-kit.git".into(),
            tag: "v1.2.3".into(),
            commit: "a".repeat(40),
            tree_sha256: "b".repeat(64),
            dependencies: std::collections::BTreeMap::new(),
            required_capabilities: required.clone(),
            approved_capabilities: std::collections::BTreeSet::from(["files.read".to_owned()]),
        };
        let previous = astra_pkg::Lockfile {
            lock_version: 1,
            packages: vec![package.clone()],
        };
        let mut current = astra_pkg::Lockfile {
            lock_version: 1,
            packages: vec![package],
        };
        current.packages[0]
            .required_capabilities
            .remove("files.read");
        preserve_package_approvals(&mut current, &previous);
        assert!(current.packages[0].approved_capabilities.is_empty());

        let mut updated = previous.packages[0].clone();
        updated.version = "1.2.4".into();
        updated.tag = "v1.2.4".into();
        updated.commit = "c".repeat(40);
        updated.tree_sha256 = "d".repeat(64);
        updated.approved_capabilities.clear();
        let mut current = astra_pkg::Lockfile {
            lock_version: 1,
            packages: vec![updated],
        };
        preserve_package_approvals(&mut current, &previous);
        assert!(current.packages[0].approved_capabilities.is_empty());
    }
    #[test]
    fn repl_reset_clears_declarations_and_expression_counter() {
        let mut declarations = "fn retained() -> Int { 42 }\\n".to_owned();
        let mut counter = 17;
        reset_repl_state(&mut declarations, &mut counter);
        assert_eq!(declarations, "");
        assert_eq!(counter, 0);
    }

    #[test]
    fn cli_rejects_unexpected_trailing_arguments() {
        assert!(!has_extra_argument(Vec::<String>::new().into_iter()));
        assert!(has_extra_argument(
            vec!["unexpected".to_owned()].into_iter()
        ));
        assert!(has_extra_argument(
            vec!["first".to_owned(), "second".to_owned()].into_iter()
        ));
    }

    #[test]
    fn test_filter_matches_labels_by_substring_and_allows_empty_selection() {
        assert!(test_matches("math adds numbers", None));
        assert!(test_matches("math adds numbers", Some("adds")));
        assert!(!test_matches("math adds numbers", Some("strings")));
        assert!(test_matches("math adds numbers", Some("")));
    }

    #[test]
    fn repl_delimiter_tracking_ignores_strings_and_comments() {
        assert_eq!(open_delimiter_count("fn value() {\n if true { 42 }\n}"), 0);
        assert_eq!(
            open_delimiter_count("fn value() { let text = \\\"} [ (\\\" # ignored }\n"),
            2
        );
        assert_eq!(open_delimiter_count("fn value() { # ignored }\n 42\n}"), 0);
        assert_eq!(
            open_delimiter_count(r#"fn value() { let text = """{ [ ( inside } ] )""" 42 }"#),
            0
        );
        assert_eq!(open_delimiter_count("let text = \\\"still open"), 1);
        assert_eq!(open_delimiter_count("([{"), 3);
    }

    #[test]
    fn repl_infers_and_executes_integer_expressions() {
        let (program, inferred) = prepare_expression("", "__repl", "40 + 2").unwrap();
        assert_eq!(inferred, "Int");
        assert_eq!(program.vm.run("__repl", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn repl_supports_boolean_and_string_expressions() {
        let (boolean, bool_type) = prepare_expression("", "__bool", "true").unwrap();
        assert_eq!(bool_type, "Bool");
        assert_eq!(boolean.vm.run("__bool", vec![]).unwrap(), Value::Bool(true));
        let (string, string_type) = prepare_expression("", "__string", "\"hello\"").unwrap();
        assert_eq!(string_type, "Str");
        assert_eq!(
            string.vm.run("__string", vec![]).unwrap(),
            Value::Str("hello".into())
        );
    }

    #[test]
    fn repl_infers_supported_collection_and_tuple_types() {
        let (list, list_type) = prepare_expression("", "__list", "[1, 2, 3]").unwrap();
        assert_eq!(list_type, "List<Int>");
        assert_eq!(
            list.vm.run("__list", vec![]).unwrap(),
            Value::list(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
        );

        let (map, map_type) = prepare_expression("", "__map", "[\"answer\": 42]").unwrap();
        assert_eq!(map_type, "Map<Str, Int>");
        assert_eq!(
            map.vm.run("__map", vec![]).unwrap(),
            Value::map(std::collections::BTreeMap::from([(
                MapKey::Str("answer".into()),
                Value::Int(42),
            )]))
        );

        let (tuple, tuple_type) = prepare_expression("", "__tuple", "(42, \"answer\")").unwrap();
        assert_eq!(tuple_type, "(Int, Str)");
        assert_eq!(
            tuple.vm.run("__tuple", vec![]).unwrap(),
            Value::tuple(vec![Value::Int(42), Value::Str("answer".into())])
        );
    }

    #[test]
    fn repl_retains_function_declarations_between_expressions() {
        let declarations = "fn add(a: Int, b: Int) -> Int { a + b }";
        let (program, inferred) =
            prepare_expression(declarations, "__call", "add(19, 23)").unwrap();
        assert_eq!(inferred, "Int");
        assert_eq!(program.vm.run("__call", vec![]).unwrap(), Value::Int(42));
    }
}
