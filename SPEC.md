# Astra Language Specification

**Status:** Phase 0 specification — approved by the project owner on 2026-12-14
**Specification version:** 0.1-draft  
**Language release target:** 0.1  
**Source of truth:** The Astra Master Build Prompt supplied for this project, with the explicit Phase 0 resolutions and proposed clarifications below.

> This document makes the original brief implementable. Decisions that add syntax or settle previously unspecified behaviour are marked **Proposed clarification**. The project owner approved this specification on 2026-12-14, authorizing Phase 1 work. That approval does not imply that later compiler phases or runtime features are implemented.

## 1. Goals and non-goals

Astra is a general-purpose, statically typed language intended to feel approachable at first use while supporting native and WebAssembly compilation. The implementation is in Rust. The priorities, in order, are correctness, clear diagnostics, user simplicity, speed, and feature count.

A beginner should be able to write `print("hi")` without learning generics, traits, capabilities, or concurrency. Advanced concepts are introduced only when used.

### 1.1 Version 1 scope

Version 1 targets command-line programs, libraries, data processing, web servers, browser applications, games through a supported host library, desktop programs, and AI applications. It includes the language features, standard-library areas, command-line commands, package manager, interpreter, LLVM backend, and proof programs listed in the master build prompt.

The following are out of scope for version 1: mobile applications, operating-system kernels, device drivers, `async`/`await` syntax, macros, and class inheritance.

### 1.2 Conformance and implementation order

A behaviour is considered part of the language only when it is specified here and covered by positive and negative tests. An implementation must not silently accept syntax or conversions that are not specified. During development, unsupported features must produce an explicit diagnostic rather than a placeholder success.

The interpreter and native backend must have the same observable behaviour for the shared language subset. WebAssembly is additionally tested wherever the platform supports the relevant standard-library operation.

## 2. Lexical structure

### 2.1 Source and identifiers

Source files are UTF-8. Identifiers are case-sensitive. Values and functions use `snake_case`, types and enum variants use `PascalCase`, and constants use `UPPER_CASE`. **Proposed clarification:** version 1 identifiers are ASCII and begin with a letter or underscore, followed by letters, digits, or underscores. UTF-8 remains supported in strings and comments. Unicode identifiers can be added later after normalization and confusable-character policy is specified.

`#` begins a line comment. `##` begins a documentation comment. Documentation comments are attached to the following declaration and are retained by the syntax representation.

### 2.2 Keywords

The reserved words are:

`let var const fn return if else match for in while break continue type enum trait impl use as pub inout parallel scope comptime defer fail catch test assert extern unsafe uses true false none and or not`

**Proposed clarification:** reserve `dyn` for explicit trait objects. Do not reserve future words until their syntax is approved.

### 2.3 Literals

The supported literals are:

- Integers: decimal (`42`, `1_000_000`), hexadecimal (`0xff`), and binary (`0b1010`).
- Floating point: decimal notation such as `3.14`.
- Strings: ordinary interpolated strings (`"Hi {name}"`), raw strings (`r"raw\\text"`), and triple-quoted multiline strings.
- Collections: lists (`[1, 2, 3]`), maps (`["a": 1]`), and the empty map (`[:]`).
- Tuples: `(1, "a")`.
- Booleans: `true`, `false`.
- Optional absence: `none`.

Underscores in numeric literals are separators only; they cannot appear at the beginning, end, or consecutively. Integer literals must fit the destination type. A literal without an expected numeric type defaults to `Int` or `Float` according to its spelling.

Ordinary quoted strings support interpolation using `{expression}`. Expressions are evaluated once, from left to right, and converted to text only for `Str`, `Int`, `Float`, and `Bool` values. Literal braces are escaped using `{{` or `}}`. Raw and triple-quoted strings do not interpolate in the initial executable subset; the behavior of triple-quoted interpolation remains a future language-design clarification.

### 2.4 Newlines and statement boundaries

Astra has no semicolon statement terminator. A newline ends a statement except when it is inside `()` or `[]`, follows a binary operator or `=`, or the next non-comment line begins with `|>` or `.`. Braces always delimit blocks or declaration bodies. Maps use square brackets, avoiding block/map ambiguity.

The parser must retain trivia (comments, whitespace, and newlines) so that `astra fmt` and the language server can preserve source intent. Declarations may appear in any order within a module.

## 3. Grammar

The grammar below is intentionally compact EBNF. Newline handling is governed by §2.4. Lexical tokens such as identifiers and literals are described in §2.

```ebnf
module          = { declaration | newline } ;
declaration     = ["pub"] (function_decl | type_decl | enum_decl | trait_decl
                  | impl_decl | use_decl | const_decl | extern_decl | test_decl) ;

function_decl   = "fn" identifier [generic_parameters] "(" [parameters] ")"
                  ["->" type] [uses_clause] block ;
parameters      = parameter {"," parameter} [","] ;
parameter       = ["inout"] identifier ":" type ["=" expression] ;
uses_clause     = "uses" capability {"," capability} ;

const_decl      = "const" identifier [":" type] "=" expression ;
type_decl       = "type" identifier [generic_parameters] "{" {field_decl} "}" ;
field_decl      = identifier ":" type ["=" expression] ;
enum_decl      = "enum" identifier [generic_parameters] "{" {enum_variant} "}" ;
enum_variant    = identifier ["(" [enum_payload] ")"] ;
enum_payload    = enum_named_fields | enum_positional_types ;
enum_named_fields = field_decl {"," field_decl} [","] ;
enum_positional_types = type {"," type} [","] ;
trait_decl      = "trait" identifier [generic_parameters] "{" {function_signature} "}" ;
function_signature = "fn" identifier [generic_parameters] "(" [parameters] ")" ["->" type] [uses_clause] ;
impl_decl       = "impl" [generic_parameters] type "{" {function_decl} "}"
                | "impl" [generic_parameters] identifier "for" type "{" {function_decl} "}" ;
generic_parameters = "<" type_parameter {"," type_parameter} ">" ;
type_parameter  = identifier [":" trait_bound {"+" trait_bound}] ;
trait_bound     = identifier ["<" type {"," type} ">"] ;

use_decl        = "use" module_path ["as" identifier]
                | "use" "python" string_literal "as" identifier ;
module_path     = identifier {"." identifier} ;
extern_decl     = "extern" string_literal ["link" string_literal] "{" {extern_function} "}" ;
extern_function = "fn" identifier "(" [extern_parameters] ")" ["->" type] ;
extern_parameters = extern_parameter {"," extern_parameter} [","] ;
extern_parameter = identifier ":" type ;
test_decl       = "test" string_literal block ;

block           = "{" {statement | newline} [expression] "}" ;
statement       = let_stmt | var_stmt | const_stmt | return_stmt | fail_stmt
                | break_stmt | continue_stmt | assert_stmt | assignment_stmt
                | loop_stmt | defer_stmt | expression_stmt ;
let_stmt        = "let" [pattern [":" type]] "=" expression ;
var_stmt        = "var" [pattern [":" type]] "=" expression ;
const_stmt      = "const" identifier [":" type] "=" expression ;
return_stmt     = "return" [expression] ;
fail_stmt       = "fail" expression ;
break_stmt      = "break" ;
continue_stmt   = "continue" ;
assert_stmt     = "assert" expression ;
assignment_stmt = expression assignment_operator expression ;
loop_stmt       = for_stmt | while_stmt ;
for_stmt        = "for" pattern "in" expression block ;
while_stmt      = "while" expression block ;
defer_stmt      = "defer" expression ;

expression      = lambda_expr | if_expr | match_expr | parallel_expr | scope_expr
                | comptime_expr | unsafe_expr | catch_expr | binary_expr
                | unary_expr | postfix_expr ;
expression_stmt = expression ;
binary_expr     = expression binary_operator expression ;
unary_expr      = unary_operator expression ;
binary_operator = "*" | "/" | "//" | "%" | "+" | "-" | ".." | "..="
                | "<" | "<=" | ">" | ">=" | "==" | "!="
                | "and" | "or" | "|>" ;
unary_operator  = "-" | "not" | "&" ;
literal         = integer_literal | float_literal | string_literal
                | "true" | "false" | "none" ;
unsafe_expr     = "unsafe" block ;
catch_expr      = expression "catch" identifier block ;
lambda_expr     = ["inout"] "(" [lambda_parameters] ")" "=>" expression
                | identifier "=>" expression ;
lambda_parameters = lambda_parameter {"," lambda_parameter} [","] ;
lambda_parameter = ["inout"] identifier [":" type] ;
if_expr         = "if" (expression | "let" pattern "=" expression)
                  block ["else" (block | if_expr)] ;
match_expr      = "match" expression "{" {match_arm} "}" ;
match_arm       = pattern ["if" expression] "=>" expression ;
parallel_expr   = "parallel" ["(" "limit" ":" integer_literal ")"]
                  (block | "for" pattern "in" expression block) ;
scope_expr      = "scope" identifier block ;
comptime_expr   = "comptime" block ;
postfix_expr    = primary {call | index | member | "?"} ;
call            = "(" [arguments] ")" ;
arguments       = argument {"," argument} [","] ;
argument        = ["inout"] [identifier ":"] expression ;
index           = "[" expression "]" ;
member          = "." identifier ;
primary         = literal | identifier | list_literal | map_literal | tuple_literal
                | block | "(" expression ")" ;
list_literal    = "[" [expression {"," expression} [","]] "]" ;
map_literal     = "[" expression ":" expression {"," expression ":" expression} [","] "]"
                | "[" ":" "]" ;
tuple_literal   = "(" expression "," expression {"," expression} [","] ")" ;
pattern         = identifier | "_" | literal | enum_pattern | tuple_pattern ;
enum_pattern    = identifier ["(" [patterns] ")"] ;
tuple_pattern   = "(" patterns ")" ;
patterns        = pattern {"," pattern} [","] ;

type            = type_atom ["|" "none"] ["!"] ;
type_atom       = identifier ["<" types ">"] | "(" types ")"
                | "fn" "(" [types] ")" "->" type [uses_clause]
                | "dyn" identifier ;
types           = type {"," type} [","] ;
capability      = identifier {"." identifier} ;
assignment_operator = "=" | "+=" | "-=" | "*=" | "/=" | "//=" | "%=" ;
```

The grammar is subject to two important parser rules:

1. `T | none` and `T!` are type constructors, not general-purpose union/result types. `none` is the only optional absence marker in version 1.
2. Generic type arguments are inferred at call sites. The grammar permits generic declarations, but not explicit generic arguments on ordinary function calls.

### 3.1 Operator precedence

From highest to lowest:

1. Calls, indexing, member access, postfix `?`.
2. Unary `-`, `not`, and explicit borrow `&`.
3. `*`, `/`, `//`, `%`.
4. `+`, `-`.
5. Ranges `..`, `..=`.
6. Comparisons `<`, `<=`, `>`, `>=` (non-associative; chaining requires `and`).
7. Equality `==`, `!=` (non-associative).
8. `and`.
9. `or`.
10. Pipe `|>` (left-associative).
11. Assignment (`=`, `+=`, etc.; statement context only).

**Proposed clarification:** define exponentiation as absent from v1 rather than leaving its precedence implicit. Boolean `and` and `or` short-circuit. Ranges are half-open for `..` and inclusive for `..=`.

## 4. Bindings, names, and scope

`let` introduces an immutable binding. It cannot be reassigned, and value collections bound by it cannot be mutated through that binding. `var` introduces a mutable binding that can be reassigned and can mutate its value collections. `const` is a compile-time constant evaluated without capabilities.

A `let` binding that contains a handle fixes which handle the name refers to; it does not freeze the handle's internal state. The intended source API is `Shared(value)` with `get`, `set`, `update`, and `downgrade`, plus `Weak.upgrade`. **Current implementation boundary:** the Phase 5 `SharedArena` / `SharedHandle` / `WeakHandle` API is currently exposed to Rust hosts; source-level constructor and member-call lowering is not yet in the executable Astra subset and must be diagnosed as unsupported until its IR/VM integration is complete.

**Proposed clarification:** names may be shadowed in nested scopes but not duplicated in the same scope. A variable is visible from its declaration to the end of its lexical scope. Declarations at module scope are order-independent.

## 5. Types and type checking

### 5.1 Built-in types

- `Int`: signed 64-bit integer; overflow and underflow panic.
- `Float`: IEEE-754 64-bit floating point.
- `Bool`: `true` or `false`.
- `Str`: immutable UTF-8 string.
- `Byte`, `Bytes`.
- Interoperability/performance types: `I32`, `U32`, `U64`, `F32`.
- Generic collections: `List<T>`, `Map<K, V>`, `Set<T>`.

#### Initial `Set<T>` contract (D033)

The initial executable set subset accepts only `Set<Int>`, `Set<Bool>`, and `Set<Str>`. Construct a set with `Set.from(list)`, where `list` is a `List<T>`; duplicate input values collapse into one member. An empty source list must have an explicit `List<T>` annotation in the current compiler subset. Instance methods are `insert(value) -> Unit`, `contains(value) -> Bool`, and `remove(value) -> Bool`. Inserting an existing value is a no-op; `remove` returns `true` only when it removed a present member. Sets are iterable with `for`, yielding each member once in deterministic ascending order: numeric order for integers, `false` before `true`, and Unicode scalar-value lexicographic order for strings. Equality compares membership and is independent of construction/insertion order. There is no set literal syntax in this subset. Other element types are rejected until the language defines executable equality and ordering contracts for them. In this initial executable subset, instance-method receivers must be named local set bindings; `insert` and `remove` require a mutable binding, while `contains` also works on an immutable binding. Generic `Set<T>` signatures are accepted by semantic analysis, but generic-function execution is not yet supported by the Phase 3 IR subset.
- Tuples, user-defined records, and enums.
- Function values: `fn(Args...) -> Result` with an optional capability set.
- Optionals: `T | none`.
- Fallible results: `T!`.
- Trait objects: **proposed** `dyn Trait`, for explicit heterogeneous storage.

There are no implicit conversions. An integer literal may be inferred as `Float` where a `Float` is expected. All other conversions must be explicit. `/` returns `Float`; `//` performs integer division; `%` is remainder.

**Proposed clarification:** integer division truncates toward zero. Division by zero panics for `/` and `//`; `% 0` also panics. Float arithmetic follows IEEE-754, except language-level checks explicitly specified for operations such as conversions.

### 5.2 Inference

Local variables are inferred. Named function parameters require types. Return types are inferred except for public and recursive functions, which require explicit return types. Lambda parameter types are inferred from context. Generic arguments are inferred from function arguments or the expected result type, never written at call sites.

A type checker must avoid cascading diagnostics: after an expression has an error type, dependent checks should suppress redundant follow-on errors while continuing to report independent errors.

### 5.3 Records and enums

Records use `type Name { field: Type }` and may declare generic parameters. Each concrete generic record instantiation has a distinct nominal runtime identity (for example, `Box<Int>` and `Box<Str>`); in the current Phase 3 VM subset, named field values infer generic arguments through supported primitive, list, map, and tuple shapes, and field types are substituted before construction and recursively checked at host boundaries. Generic records with no field inference evidence require a concrete expected type. Nested generic record compositions recursively substitute concrete arguments through nested record, list, map, and tuple types, retain distinct nominal identities for each instantiation, and validate nested identities and fields at host boundaries; recursive record declarations use bounded placeholder metadata during instantiation. Inference flows from nested record values into enclosing generic records. The current executable record subset requires named construction and supports read-only field access plus direct field assignment through a mutable local record binding (for example, point.x = 42). Assignment through immutable bindings, unknown fields, and nested field paths is rejected; record values remain value-owned without shared mutable aliases. Field-default expressions are evaluated as typed compile-time constants during lowering in the Phase 3 executable subset; defaults are materialized before VM execution. Fields may have default expressions. Enums are tagged, algebraic data types and may declare generic parameters. Each concrete generic enum instantiation has a distinct nominal runtime identity (for example, `Option<Int>` and `Option<Str>` are different types); payload types are substituted before executable lowering and recursively checked at host boundaries. In the current Phase 3 VM subset, generic enum constructors infer type arguments from primitive, list, map, and tuple payload values, as well as other statically typed expressions such as local values and function results, when all generic parameters are evidenced consistently; payload-free variants require a concrete expected type from a function parameter/return or an explicitly annotated local. Records and enums derive equality, hashing, printing, JSON conversion, and database row conversion when every field supports the relevant operation.

Methods are declared in `impl Type`. A mutating receiver must be explicitly `inout self`. An enum `match` must be exhaustive. Guards do not count as coverage for a variant; the compiler reports missing cases.

### 5.4 Traits, generics, and heterogeneous collections

Traits define method contracts. `impl Trait for Type` supplies an implementation. Trait method signatures may declare unbounded method type parameters; implementation method signatures must match their arity and parameter/result types after alpha-renaming. Generic methods are not object-safe. Generic constraints use `T: Trait`; traits with type parameters may be constrained with parameterized bounds such as `T: Convert<Int>`. Bound arguments are resolved in the complete generic-parameter scope (including parameters declared later in the list), substituted at generic call sites, and matched against the exact trait instantiation. A bare bound names a zero-argument trait. Generic calls are monomorphised where possible; normal generic use does not require the programmer to write type arguments.

**Implemented semantic subset:** generic trait method bounds are substituted through supported enclosing trait/implementation parameters. Instance calls on named concrete types resolve matching inherent methods before trait-implementation methods; multiple matching trait methods are ambiguous (E2131). Generic implementation arguments and bounds are resolved from the receiver. Object-safe trait-object method dispatch, static associated functions, and imported inherent/trait method resolution are supported by the semantic checker. Runtime dispatch and code generation remain future work.

**Proposed clarification:** parameterized trait bounds are supported in generic functions, records, enums, traits, and implementations. For example, `fn convert<T: Convert<U>, U>(value: T, target: U) { ... }` is valid; the `U` in the bound refers to the generic parameter declared later in the same parameter list.

**Proposed clarification:** ordinary trait calls use static dispatch. Heterogeneous values are supported only through explicit trait objects such as `List<dyn Area>`. A trait object is an owned type-erased value containing a data pointer/handle and a vtable. Only object-safe traits may be used as `dyn Trait`; methods with generic parameters or unsupported `Self`-returning signatures are not object-safe. No implicit boxing or implicit conversion to a trait object occurs.

### 5.5 Function types and effects

A function type records parameter types, result type, and required capabilities. The proposed spelling is:

```astra
fn(Int) -> Str uses net, files.read
```

A function requiring fewer capabilities can be used where a function requiring a superset is expected; a function requiring additional capabilities cannot be used where the caller has not granted them. The implementation must check this rule for function values and higher-order functions, not merely for direct calls.

## 6. Functions and evaluation

Functions use `fn name(params) [-> Type] [uses capabilities] { ... }`. Parameters may have defaults and may be supplied by name. Positional arguments must precede named arguments. Duplicate, unknown, and missing required arguments are diagnostics.

The last expression in a block is its value. `return` exits the current function. Inside a lambda, `return` and `?` apply to that lambda. A plain `T` returned where `T!` is expected is lifted into a successful result.

Closures capture variables by value. Assigning to a captured variable is rejected with a suggestion to use `Shared` for intentional shared mutation.

## 7. Control flow and pattern matching

`if` is an expression. Conditions must be `Bool`. `for` iterates over ranges and iterable values. Iterating a `Map<K, V>` visits entries in deterministic ascending key order using a snapshot captured when the loop starts; mutations to the source map during iteration do not change the captured entries. Each loop binding receives a two-element tuple `(key, value)`, where index `0` is the key and index `1` is the value. `while` repeats while its condition is true. `break` and `continue` apply to the innermost eligible loop. `match` is exhaustive and supports enum, tuple, literal, and binding patterns. Pattern matching does not perform implicit numeric or string conversions.

`defer expression` evaluates the expression when the current lexical scope exits, including on ordinary early return and fallible return. Defers execute in last-in, first-out order. A panic also runs safe defers during stack unwinding where possible; the panic path must not mask the original panic with a second panic.

## 8. Optionals, errors, and panics

`T | none` represents an optional value. `Some(value)` constructs a present value and `none` constructs absence; matching uses `Some(binding)` and `none`, and a match must be exhaustive. Guards do not count toward exhaustiveness. There is no other null value. `T!` represents either a value of type `T` or an error.

For an optional value, postfix `?` unwraps `Some(value)`; if the value is `none`, the current function immediately returns `none` and must itself have an optional result type. The operand is evaluated once. Optional absence remains distinct from fallible errors, and `catch` does not handle it. For a fallible value, postfix `?` propagates an error to the caller without converting it into a panic. `value catch err { handler }` handles a fallible value: the success value and handler result must have the same type, `err` is a scoped `Error` binding, and the handler may terminate by returning or failing. `catch` does not handle optional absence. `fail` is valid only in a fallible function and accepts either a `Str` message or an `Error` value. The Phase 3 VM implements this flow for the executable subset; `astra run` prints successful `Ok(value)` results and exits 0; an unhandled top-level `Err(message)` is printed to stderr and exits 1. The REPL displays fallible results without terminating.

Expected failures use the fallible type and are not hidden exceptions. Panics represent programmer errors or violated runtime invariants, including out-of-range indexing, integer overflow, division by zero, and failed assertions. VM panics remain separate runtime errors and are not caught by `catch`; source-mapped runtime diagnostics include the failing source region and ordered call stack. Ignoring an unused `T!` value is a compile error.

`Error` is the semantic type of values bound by `catch`; `fail Str` constructs a root error and `fail Error` forwards an existing structured error. The VM error value carries a message and optional nested cause. Hosts can construct errors with `ErrorValue::new` and `ErrorValue::with_cause`, and inspect them through `message()` and `cause()`. Postfix `?` and `catch` preserve the complete value; default display remains concise and shows the outer message. Source-mapped runtime diagnostics include the failing source region and ordered call stack. `T!` is a result wrapper. No arbitrary exception-catching is introduced in v1. Panic recovery is not a general control-flow feature.

## 9. Values, ownership, and memory

Lists, maps, sets, tuples, and records behave as values with copy-on-write storage. Assignment or ordinary argument passing does not create surprising shared mutable aliases. Mutation is allowed only through a mutable binding or an explicit `inout` reference. `add_tax(&prices)` is the explicit in-place form.

Reference counting is automatic. Ordinary local value containers use non-atomic reference counts when confined to one task. Explicit shared handles such as `Shared<T>` and concurrency handles use thread-safe atomic ownership. Immutable values sent across task boundaries are copied/frozen into a task-safe representation; non-thread-safe mutable aliases cannot cross task boundaries.

Cycles are only permitted through `Shared` references. The Phase 5 host runtime provides `Shared<T>`, `Weak<T>`, and a bounded safe-point cycle collector for Shared graphs. Collection is quiescent/single-threaded; concurrent collection requires a scheduler-wide barrier and stress tests in Phase 8. Source-level construction and method dispatch remain outside the current executable subset. **Risk:** cycle collection is a significant runtime feature and must pass broader graph, latency, and failure-path tests before Phase 5 is declared complete.

Buffers may be mutated in place when uniquely owned. Runtime tests must verify that copy-on-write mutations do not change other values and that all allocations are released at test exit where the test's ownership scope permits it.

## 10. Modules and imports

Each file is a module. `use web` imports a module; `use utils.text as text` aliases a module. Only `pub` declarations are visible outside their module. Circular imports produce a clear diagnostic. Name resolution is deterministic and does not depend on filesystem enumeration order.

Python module imports use the explicit form `use python "numpy" as np`; they are only available in native builds and require the `python` capability.

## 11. Concurrency

Concurrency is structured. A task cannot outlive the lexical `scope` that created it. `parallel { ... }` evaluates independent expressions concurrently and returns their results as a tuple in source order. `parallel(limit: N) for item in values { ... }` maps work concurrently with at most `N` tasks and returns results in input order.

The first task failure cancels sibling tasks. Cancellation is cooperative and checked at I/O, channel, and sleep boundaries. Scope exit waits for all child tasks. A task may receive only immutable values, copies/frozen values, and thread-safe handles. Mutable local aliases and `inout` references cannot cross task boundaries.

`Channel<T>` is a typed, thread-safe channel. Sending to a closed channel and receiving after closure are fallible outcomes and must be specified in its public API. Closing is idempotent. Channel operations participate in cooperative cancellation.

## 12. Compile-time execution

`comptime { ... }` executes in the interpreter during compilation. It has no capabilities, cannot read files, inspect environment variables, launch processes, or reach the network. The evaluator has deterministic step and memory limits. Limit exhaustion produces a normal source diagnostic, not a compiler crash.

The same evaluator should be reused for `const` values where possible. Compile-time evaluation must not execute native or Python code.

## 13. Capabilities and safety boundary

The initial capability vocabulary is `net`, `files.read`, `files.write`, `process`, `env`, `native`, and `python`.

Private functions infer their capabilities inside a project. Public functions in published packages declare their requirements in their signatures. Higher-order functions require the union of capabilities of the function values they call. Standard-library functions declare actual effects; for example, database persistence may require `files.read` and `files.write`, not `native` merely because an implementation uses platform bindings internally.

Capabilities are a compile-time guardrail and an audit mechanism, not a sandbox. `unsafe`, native libraries, and Python code can bypass Astra-level restrictions. Documentation and package audit output must state this plainly. Package installation must never run dependency code.

## 14. C and Python interoperability

C declarations use `extern "C" link "library"`. Calling C requires an explicit `unsafe` block and the `native` capability. The semantic-analysis slice assigns both `native` and a lexical unsafe-call requirement to every declared external function. Calls require the `native` capability and must occur inside an explicit `unsafe { ... }` block; the requirement survives function-value aliases, and an unsafe block does not extend into a deferred lambda body. ABI validation and foreign linking/execution remain unimplemented. Only ABI-safe types may cross the boundary; Astra strings, lists, maps, closures, and records are not passed by value unless a specific ABI representation is defined. Raw pointers, if exposed, are opaque and may only be dereferenced in `unsafe` code.

The interpreter must not pretend that a C call is portable to all targets. On native hosts it uses an explicit ABI bridge. The LLVM backend emits direct calls where possible. WebAssembly rejects native C calls unless an explicitly supported wasm import/ABI is provided.

The current `check_project` semantic API resolves aliased public functions and function values, public records and generic records, enums and payloads, traits and trait objects, generic trait bounds, inherent/trait methods, and transitive public module re-exports across a supplied dot-separated module map. It checks import visibility, missing modules, duplicate aliases, and circular imports. Python-library imports use the explicit syntax `use python "library" as alias`; they are parsed but Python symbol signatures and the optional native Python bridge are not implemented. When added, the bridge must be optional, native-only, require the `python` capability, avoid linking Python for programs that do not import it, and use explicit conversions with fallible errors.

## 15. Web and WebAssembly

The standard library offers a server module (`web`), safe HTML construction (`html`), and browser-only DOM support (`dom`). HTML output is escaped by default. Raw SQL methods accept constant query strings, with values supplied as parameters. Handler errors become logged 500 responses without leaking internal details.

`astra build --target wasm` emits a `.wasm` module, a small JavaScript loader, and an HTML entry page. The browser runtime provides DOM and browser I/O imports. A target capability check rejects operations unavailable in the browser, such as unrestricted filesystem or process access.

**Critical design constraint:** a browser main thread cannot be synchronously blocked while waiting for Promise-based I/O. See §20, question 1. The recommended source-level design is ordinary blocking-style Astra code with compiler-generated suspension/state-machine lowering at supported browser I/O boundaries. This is a major compiler feature and must be proven with a small prototype before the web phase. No `async`/`await` syntax is exposed to users.

## 16. Package manager and dependency security

A package is a Git repository with `astra.toml` at its root. `astra add github:owner/repo@v1.2.0` resolves a tag to a full commit SHA and content hash. `astra.lock` records source, tag, SHA, content hash, and approved capabilities.

Packages are downloaded into a shared cache and installed per project. Hashes are verified on every install; moved tags are detected. Nested dependencies, version conflicts, and cycles produce clear diagnostics. Archives are checked against path traversal, unsafe symlinks, and size limits. No package code, build scripts, or bundled binaries run during installation. Dependency tasks never run automatically. `GITHUB_TOKEN` is read only from the environment and is never logged.

**Proposed clarification:** multiple major versions of the same package may coexist under distinct dependency aliases. Within one major-version identity, the resolver selects one version satisfying the graph's compatible constraints. A package's major version is part of its module identity; types from separate major versions are distinct and require explicit conversion. Lockfiles remain the reproducibility authority.

## 17. Standard library surface

The v1 standard-library modules are the ones in the master build prompt: `prelude`, `text`, `collections`, `files`, `path`, `process`, `env`, `cli`, `json`, `csv`, `toml`, `http`, `web`, `html`, `db`, `time`, `math`, `random`, `crypto`, `log`, `testing`, `dom`, and `ai`.

The standard library is written in Astra wherever practical. Every public function has a documentation comment and a tested example. Cryptography wraps an audited library; Astra must not implement cryptographic primitives itself. Browser-only APIs are unavailable in native targets, and native-only APIs are unavailable in browser targets unless an explicit host bridge exists.

This specification defines the module surface, not every function signature. Each module must receive its own API reference and tests before it is considered complete.

## 18. Command-line interface

The v1 command set is:

| Command | Contract |
|---|---|
| `astra new <name> [--web\|--cli\|--lib]` | Create a project from a template. |
| `astra run [file] [-- args]` | Run with the interpreter. |
| `astra repl` | Interactive interpreter with `:type` and `:help`. |
| `astra build [--release] [--target wasm]` | Build a native binary or wasm bundle. |
| `astra check` | Parse, resolve, and type-check without code generation. |
| `astra fmt [--check]` | Apply/check the one canonical formatter style. |
| `astra test [filter]` | Run `test` blocks. |
| `astra bench` | Run project benchmarks. |
| `astra add <spec>` / `astra remove <name>` | Manage dependencies. |
| `astra install [--locked] [--offline]` | Install from the lockfile. |
| `astra update [name]` | Update within allowed versions. |
| `astra audit` | List capabilities of every dependency. |
| `astra do <task>` | Run a declared project task. |
| `astra doc` | Generate HTML documentation. |
| `astra explain <code>` | Explain a diagnostic code with examples. |
| `astra lsp` | Start the language server. |

Tests live beside source code. A failed assertion prints both actual and expected values. `--json` emits machine-readable diagnostics.

## 19. Diagnostics and quality requirements

Every diagnostic has a stable code, source location, concise plain-English message, and a fix suggestion where practical. Multiple independent errors are reported without cascades. The compiler must not crash on malformed user input; an internal compiler error is a bug.

Examples and invalid programs are acceptance tests. The lexer, parser, and type checker are fuzzed. Formatting must be idempotent and semantics-preserving. Runtime allocations are counted in test builds; sanitizers are used for the runtime. CI targets Linux, macOS, and Windows.

Performance targets from the master prompt are goals, not claims. Results must include machine, compiler version, build flags, and raw measurements. If a target is missed, the project reports it and explains why.

## 20. Phase 0 design questions: options, trade-offs, recommendations

### 20.1 Blocking-style I/O in the browser without `async`/`await`

**Option A — True synchronous blocking.** This cannot safely wait for browser Promise-based I/O on the browser main thread; it would freeze the UI or be impossible for the API being called.

**Option B — Expose callback/event APIs.** This is compatible with browsers and comparatively simple, but pushes asynchronous control flow into user code and weakens the desired blocking-style experience.

**Option C — Compiler-generated suspension.** Source functions remain ordinary Astra functions. The compiler marks browser-I/O call chains as suspendable and lowers them to a continuation/state machine (or a compatible WebAssembly suspension mechanism), while the JS loader resumes execution when the Promise settles. This preserves the source-level style but substantially complicates IR, debugging, and stack traces.

**Recommendation:** Option C, with a strict prototype gate before Phase 9. If the prototype cannot preserve ordinary control flow and useful source traces without excessive complexity, fall back to a small event-oriented browser API rather than pretending the browser can block.

### 20.2 Safe and fast reference counts across tasks

**Option A — Atomic reference counting everywhere.** Easiest uniformity and safe cross-thread sharing, but every ordinary value copy pays atomic overhead.

**Option B — Local non-atomic counts plus atomic shared handles.** Fast local value semantics; only deliberately shared handles pay atomic costs. Cross-task immutable values must be cloned/frozen into a task-safe representation.

**Option C — Tracing garbage collection.** Avoids per-object reference-count traffic but adds a more complex collector and runtime pause/latency concerns.

**Recommendation:** Option B. Local COW containers use non-atomic reference counts. `Shared<T>`, channels, servers, and other cross-task handles use atomic ownership. The compiler/runtime prevents a local non-atomic alias from crossing a task boundary. This keeps sharing explicit and aligns with the language's safety model.

### 20.3 C calls from the interpreter

**Option A — Do not support interpreter C calls until native builds.** Simple and safe, but means `astra run` cannot execute some otherwise valid programs.

**Option B — `libffi`-style ABI bridge.** Supports runtime-selected C signatures but adds a native dependency and ABI validation complexity.

**Option C — Generate typed wrapper thunks.** Strongly typed and efficient, but requires per-signature wrapper generation and a platform toolchain.

**Recommendation:** Option B behind the optional native FFI feature, with a carefully limited ABI-safe type set. Option C is a fallback if the ABI bridge proves difficult to package. The project owner must approve any substantial new dependency before it is added. `unsafe` and `native` remain mandatory. Interpreter FFI is native-only; wasm rejects it unless a wasm import is explicitly declared.

### 20.4 Installing LLVM and a linker on Windows, macOS, and Linux

**Option A — Require users to install LLVM manually.** Lowest packaging burden, highest friction.

**Option B — Bundle the matching LLVM runtime with Astra installers.** Best user experience but increases download size and per-platform packaging work.

**Option C — Ship a separate optional compiler backend package and keep interpreter/check tools independent.** Small base install and clearer failure modes, but native `build` requires a one-time backend install.

**Recommendation:** Option C initially, with Astra's official installer offering to install the matching LLVM backend automatically. `astra run`, `check`, and `repl` must not require LLVM. Developer setup uses prebuilt LLVM packages and a host linker. Pin the LLVM major/minor and the Inkwell feature together. Proposed baseline for this draft: LLVM 23.1.7, Inkwell 0.11.0 with `llvm23-1`, and Rust 1.85 or newer. The exact LLVM patch is pinned in CI and release tooling.

### 20.5 Heterogeneous values sharing a trait in one list

**Option A — Require separate homogeneous lists.** Simple and fully static, but fails common heterogeneous use cases.

**Option B — Implicit trait objects.** Convenient but hides allocation and dynamic dispatch costs.

**Option C — Explicit trait objects (`dyn Trait`).** Makes dynamic dispatch and type erasure visible at the use site.

**Recommendation:** Option C. Use `List<dyn Trait>` for heterogeneous values. It is explicit, has a predictable vtable representation, and can coexist with monomorphised generics. Enforce object-safety rules and do not implicitly box values.

### 20.6 Capabilities in function types

**Option A — Keep capabilities only on declarations.** Simple syntax, but function values can hide effects from higher-order callers.

**Option B — Include a capability set in function types.** More precise checking and safer callback composition, at the cost of richer type checking and diagnostics.

**Recommendation:** Option B. Use `fn(Args...) -> Result uses cap_a, cap_b`. Private function effects may be inferred; public APIs and published packages must make their effect requirements explicit. A callback's effect set is checked at every call site.

### 20.7 Two major versions of one package

**Option A — Exactly one version per package name.** Simple but creates dependency conflicts for unrelated libraries.

**Option B — Permit multiple major versions under distinct aliases.** More flexible; increases binary size and means types from the two versions are distinct.

**Option C — Allow unrestricted multiple versions.** Flexible but can duplicate libraries unnecessarily and complicate native linking.

**Recommendation:** Option B. Resolve one compatible version per package-major identity, allow two major versions side by side only with explicit aliases, and record all resolved commits and hashes in the lockfile. Never silently unify types from different major versions.

## 21. Known risks and required clarifications for later phases

The following items are too consequential to leave implicit:

1. Browser suspension lowering (§20.1) must be prototyped before promising synchronous-looking browser I/O.
2. The runtime cycle collector (§9) needs a concrete algorithm, latency bounds, and stress tests.
3. The exact `Error` representation and panic/unwind rules need to be approved.
4. The FFI ABI-safe type set and dependency choice must be approved before adding a large dependency.
5. `dyn Trait` is a proposed syntax addition; the project owner must approve it or choose homogeneous-only collections.
6. The public grammar needs final decisions for multiline string interpolation, record construction syntax, map/set APIs, numeric edge cases, and imports from package aliases.
7. The LLVM toolchain strategy must distinguish developer dependencies from end-user runtime requirements.
8. The game proof program depends on a supported graphics/windowing library and platform packaging; that choice is not yet specified.
9. The AI module needs provider-neutral interfaces, structured output semantics, and a mock-provider contract before implementation.
10. The stated speed targets are ambitious and machine-dependent; they need benchmark methodology and published baselines.

### Record field defaults (D027)

A record field may declare a default expression. A named record constructor may omit a field only when that field has a default; explicitly supplied values override defaults. Defaults are pure compile-time expressions evaluated during lowering, must match the concrete field type after generic substitution, and cannot reference locals, call functions, or perform effects. The initial executable subset supports scalar literals and the bounded constant operators documented in the architecture. Missing fields without defaults remain errors. Record storage remains in declaration order, with all defaults materialized before VM execution.

Phase 0 approval was recorded on 2026-12-14. Phase 1 syntax work is underway; later phases remain gated by their own acceptance criteria and project-owner review.
\n### Generic method bounds and enclosing parameters\nGeneric method bounds may reference generic parameters declared by the enclosing trait or implementation. When an implementation supplies concrete trait arguments or a method is resolved on a concrete generic receiver, those arguments are substituted recursively into the bound before checking the required trait proof.\n
\n### Object-safe trait-object dispatch\nA value typed as dyn TraitName supports calls to object-safe instance methods declared by that trait. The receiver is supplied by member access; the callable signature exposes only the remaining parameters. Method effects and inout modes remain part of the callable contract, including when the method value is stored in a local binding. Unknown members are rejected.\n
\n### Static associated functions\nAn inherent implementation may declare a function without an implicit receiver parameter. It is called through TypeName.function(arguments). Generic parameters declared on the function are inferred from call arguments. Static functions inside generic implementation blocks are currently unsupported when implementation type arguments cannot be inferred from a receiver.\n

### Runtime diagnostics (D030)

Runtime failures retain source spans and function-call context through VM execution. The CLI reports the failing file, one-based line and column, and the ordered call stack when source text is available. These diagnostics describe VM runtime failures; a returned `T!` error remains an expected fallible value and follows the separate unhandled-fallible CLI behavior.
