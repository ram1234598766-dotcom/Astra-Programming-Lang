# Changelog

All notable changes to Astra are recorded here.

The project is in pre-release development. Changes remain under **Unreleased** until the release gates are satisfied.

## [Unreleased]

### Added
- Expanded Phase 2 project imports to resolve public records, generic records, enums, traits, trait objects, generic trait bounds, inherent and trait methods, and transitive public module re-exports.
- Added recursive function-effect subtyping for nested function values, contravariant callback-parameter checks, imported public effect propagation, and terminating-expression return-flow checks.
- Added regression coverage for cross-module effects, imported symbols and constructors, generic trait dispatch, transitive re-exports, callback effect variance, and branch-terminating initializers/assignments.
- Final Phase 2 completion validation on Windows: 369 workspace tests passed (4 diagnostics, 307 semantic, 58 syntax); formatting, workspace check, semantic Clippy with warnings denied, diff check, and targeted secret scan passed.
- Phase 0 language specification, architecture, decision log, and project status; Phase 0 approval recorded on 2026-12-14.
- Root Cargo workspace with astra-diagnostics and astra-syntax crates.
- UTF-8-safe lexer, source spans, trivia retention, structured diagnostics, and Unicode-aware diagnostic rendering.
- Typed AST and recursive-descent / Pratt parser for expressions, statements, functions, constants, tests, records, enums, traits, implementations, imports, and external declarations.
- Parenthesized typed/inout lambdas, match patterns and guards, parallel expressions, parallel-for, named scopes, and syntax-only unsafe/comptime blocks.
- Token-aware canonical formatter with idempotence and literal/comment-preservation tests.
- A 50-program malformed-source diagnostics corpus spanning 10 invalid forms, plus a deterministic UTF-8 fuzz-corpus test.
- Windows-local validation: formatting check, workspace check, and all 55 workspace tests pass.

### Notes
- The 55 passing tests cover the diagnostics and syntax crates only; they do not prove that later compiler phases or runtime semantics exist.
- Parallel, scope, unsafe, and comptime are syntax-only at this stage.
- No installable compiler release or platform release archives have been published.
- The read-only GitHub Actions workspace validation workflow passed hosted run 49594666724; subsequent Phase 2 completion changes require their own hosted run after publication.

### Phase 2 started
- Added the `astra-sema` crate with initial semantic type representations, declaration indexing, lexical binding checks, basic expression/function type checking, and direct capability validation.
- Added 78 semantic-analysis unit tests, including record field/member checks, named record-constructor checks, match-arm binding visibility, trait contract validation, implementation body checking, enum constructor/pattern payload checks, guarded-arm handling, and enum/boolean exhaustiveness; the complete workspace passed all 133 tests in the final local Windows validation.
- Added diagnostics for unknown traits, missing required methods, incompatible method signatures, duplicate methods in trait implementations, duplicate trait implementations, duplicate trait method declarations, and methods not declared by a trait.
- Added semantic diagnostics for duplicate record fields, unknown/missing/duplicate constructor fields, wrong constructor field types, and invalid member access.
- Basic trait method conformance, implementation body checking, and positional/named enum payload validation are implemented; trait bounds, object safety, nested/optional exhaustiveness, complete generic inference, and complete effect inference remain outstanding; basic function generic inference is now available.

- Tightened trait conformance diagnostics: duplicate trait method declarations (E2106), duplicate trait implementations (E2105), and undeclared implementation methods (E2104) are now rejected.
- Added basic structural generic function type inference for scalar and nested list parameters, conflict detection for inconsistent generic arguments, and per-function generic-name scoping. Generic record field access and generic enum match-pattern payloads now substitute type parameters; generic record constructor inference without field type evidence, generic methods, and general constraint solving remain incomplete; generic enum constructor inference is supported when payload values provide type evidence.
- Made enum-variant exhaustiveness conservative: a refutable payload pattern such as Success(1) no longer counts as covering every Success value.
- Added generic trait-bound validation at direct generic function call sites. A bound is accepted only when the inferred concrete type has a matching trait implementation; unknown traits and unsatisfied bounds produce E2073/E2074. Generic trait-bound propagation through higher-order generic calls and generic trait argument substitution remain incomplete; generic implementation targets and Self receiver substitution are covered for current supported forms. Higher-order capability/effect propagation for function values and closures is implemented.
- Tightened generic-bound validation to distinguish actual trait declarations from ordinary nominal types; added a regression test for a record name incorrectly used as a trait bound.
- Generic trait-bound proofs now flow through nested generic function calls: a caller's declared bound satisfies a callee's matching bound, while an unbounded caller parameter is rejected. Added positive and negative regression tests.

- Added recursive generic type substitution for record field access and enum payload pattern bindings, including nested list payloads; added positive and negative regression tests.
- Generic enum constructor calls now infer type arguments from positional or named payload values, including nested generic payload shapes; added positive, nested, and incompatible-type regression tests.
- Generic enum constructor inference now handles nested payload shapes; the semantic crate passes targeted Clippy with warnings denied. Workspace-wide Clippy still reports pre-existing Phase 1 syntax-crate lints.
- Generic record constructor calls now infer type arguments from named field values, including nested collection fields; incompatible inferred types are rejected.
- Trait implementation checking now substitutes `Self` with the concrete implementation target in method signatures and bodies, enabling receiver field access and rejecting mismatched receiver types.
- Function-value calls now enforce their carried capability requirements; lambda bodies infer requirements from direct calls and function values, and closure creation defers capability checks until invocation. Higher-order callback parameters and returned closures preserve explicitly annotated function-type effects. Added positive and negative regression tests.
- Added basic fallible propagation validation: `?` now requires an enclosing fallible return type, and the propagated inner value is checked against the function return type. Lambda bodies do not inherit an enclosing function return context. Added positive and negative regression tests.
- Generic trait declaration parameters are now scoped while indexing trait method signatures. Duplicate generic parameters on records, enums, traits, and functions are diagnosed, as are duplicate named enum payload fields. Added positive and negative regression tests.
- Generic implementation parameter scopes are now available while resolving implementation targets, method signatures, and bodies. Added regression tests for generic record targets and incorrect `Self` receiver substitution.
- Record constructor validation now distinguishes required fields from fields with declared default values. Constructors may omit defaulted fields but still must supply every field without a default; positive and negative regression tests cover both cases.
- Generic nominal type references now validate generic argument arity for records and enums. Missing and excess arguments, including arguments on non-generic types, produce E2076 diagnostics; five positive/negative regression cases cover record and enum declarations.
- Trait implementation signature checking now also compares inout parameter modes; generic record and enum constructor/pattern inference has additional positive and negative coverage.
- Generic trait bounds on functions, records, enums, traits, and implementations are now validated after trait indexing, making results independent of declaration order. Unknown traits are diagnosed even when declarations are unused; duplicate bounds produce E2077. Implementation-level bounds are also available inside implementation method bodies and nested closures, and can satisfy nested generic calls without granting undeclared bounds. Generic function values now retain their generic parameter and trait-bound metadata through local aliases, infer argument and result types at indirect call sites, and validate trait requirements against concrete implementations or enclosing generic bounds. Their capability requirements are also preserved and enforced at indirect calls. Generic function values can now satisfy annotated higher-order callback parameters: generic arguments are specialized from surrounding call-site evidence and trait bounds are checked against concrete implementations or enclosing proofs. Added a deterministic 500-program semantic-analysis stress corpus spanning generic records/enums, traits, callbacks, and capability-bearing functions. Added trait-object safety checks: generic traits, Self-returning methods, and non-receiver Self parameters are rejected when used as `dyn Trait`; a direct `self: Self` receiver remains allowed, and non-trait types are rejected. Object-safety failures use their own diagnostic code (`E2120`), preserving existing enum-constructor duplicate-field diagnostics (`E2113`); added a regression test. Function return-flow analysis now checks that every control-flow path either returns explicitly or yields a tail value. Conditional returns from only one branch no longer incorrectly satisfy a non-optional function return requirement; both-branch returns and a later unconditional return are accepted. Nested conditionals are checked recursively, while returns only inside a potentially unexecuted loop do not satisfy the function's return requirement. Lambda bodies now start with an independent loop-control context, so `break` and `continue` inside a closure cannot target an enclosing loop; direct loop control remains valid, and loops created inside a lambda retain their own local break/continue scope. `fail` statements now require a fallible enclosing return type (E2063), terminate the current control-flow path, and cannot inherit a surrounding function's fallible context inside a lambda. Higher-order calls now contextually type lambda parameters from concrete callback signatures, including calls through function-valued parameters; they check lambda results against the expected return type and infer the lambda body's capability requirements before validating the callback effect contract. Generic direct and function-value calls first infer type arguments from non-lambda arguments, then use the resolved types to contextually type lambda arguments regardless of argument order. Function return-flow analysis now recognizes a match expression with an unguarded wildcard/binding arm when every arm terminates, including guarded arms with a terminating fallback, allowing exhaustive return-only match bodies. Expected-type propagation now flows from annotated local bindings and explicit return statements into list and tuple literals, allowing empty and nested collections to acquire their element types from context and still rejecting mismatched elements.
- Generic record and enum constructor inference now rejects conflicting type evidence across fields or payload values (E2072/E2119).
- Optional propagation now requires an optional-returning function (E2062), alongside the existing fallible propagation checks; positive and negative regression tests were added.

- Added generic trait arguments in implementation headers (for example, impl Convert<Int> for Point), substituted trait type parameters into required method signatures, and added positive, negative-signature, and arity diagnostics tests (E2112).

- Reworked match exhaustiveness into a recursive pattern-matrix check for booleans, optionals (
one / Some(value)), tuples, nested enum payloads, and concrete generic enum payload types. Tuple coverage now checks constructor combinations rather than independent columns; guarded arms remain excluded. Added eight regression tests across optional, nested enum, tuple-correlation, and generic-enum cases.

- Tightened wildcard-row specialization in the recursive pattern matrix so wildcard tuple rows combine correctly with specific constructor rows; added a regression test for mixed wildcard/specific tuple coverage.

- Strengthened ? propagation checking: the propagated success value must now match the enclosing fallible/optional function's inner return type. Added negative tests for incompatible fallible and optional payload types.


- Contextual generic result inference now uses annotated binding and return types to infer type parameters for generic function calls, including zero-argument generic factories. Function tail expressions are checked against declared return types, allowing generic empty collection literals to be checked without losing their type parameter. Added positive and negative regression coverage.
- Expected-type inference now also specializes generic record constructors from annotated binding/return types, including empty generic records with no field evidence; added a regression test.
- Expected-type inference now specializes empty generic enum variants from annotated binding/return types, including variants with no payload values; added a regression test.
- Contextual type checking now propagates expected map key/value types through map literals, including empty maps, and rejects incompatible keys or values. Added positive and negative regression tests.
- Contextual type propagation now reaches both branches of conditional expressions, including nested blocks, and validates each branch against the expected result type. Added positive and negative regression tests.
- Expected result types now propagate into `match` expression arms, allowing empty list and map literals in each arm to infer from the enclosing type. Incompatible arm values are rejected, and return-only terminating arms preserve existing control-flow semantics. Added three regression tests.
- Contextual callback types now flow into lambda result expressions, allowing an empty collection returned by a lambda to infer its element type; incompatible collection elements are rejected. Added positive and negative regression tests.
- Generic trait implementation registry keys now include concrete trait arguments. Separate parameterizations for the same target are allowed, bare generic bounds do not match parameterized implementations, and wrong-arity implementations cannot satisfy generic bounds, and duplicate parameterized implementations are diagnosed; added regression coverage.


### Parameterized generic trait bounds
- Generic bounds now parse and preserve type arguments (for example, T: Convert<Int>), validate trait argument arity (E2078), substitute bound arguments at call sites, and match exact parameterized trait implementations. Parameterized proofs propagate through nested generic calls, generic function-value aliases, callback parameters, and implementation-level bounds into method bodies. Bound type names are checked for unknown types. Cross-parameter references inside trait-bound arguments remain unsupported. Added positive, negative, arity, forwarding, and parser regression tests.

### Forward-referenced generic bound arguments
- Generic trait-bound arguments can refer to any parameter in the full generic parameter list, including later parameters. Function generic scopes are now restored after each function, preventing type-parameter names from leaking into later declarations. Added forward-reference, unknown-type, independent-scope, and implementation-method regression tests. Updated the language grammar and recorded the proposed clarification in DECISIONS.md.

- Added renamed-parameter substitution and mismatched-bound forwarding regression tests; validated forward-referenced bounds on records and enums and the parser grammar for forward references.

### Contextual generic enum payload inference
- Expected enum result types now flow into constructor payload expressions before inference. Nested empty lists, named payloads, and nested generic calls infer from the enclosing enum type; incompatible nested payload element types are rejected. Added positive and negative regression tests.

### Generic trait method signatures
- Trait method signatures now accept generic method parameters. Trait implementation conformance alpha-normalizes method parameter names and checks generic arity, parameter/result types, effects, and inout modes. Generic methods are excluded from trait objects; generic method bounds support concrete and method-generic arguments, including forward references; enclosing trait/implementation generic references receive E2122 until substitution is supported. Direct instance method calls on named concrete types are resolved; trait-object, static, and imported/external dispatch remain unimplemented.

### Function effect subset compatibility
- Function values may now be used where a callback type permits a superset of their required capabilities. Functions requiring capabilities outside the expected callback set are rejected. Generic callback inference follows the same rule. Added positive and negative tests; transitive/private inference and full nested effect subtyping remain incomplete.

### Same-module private function effect inference
- Private functions now infer their required capabilities across direct calls, function-value calls, and invoked callbacks. A fixed-point pass handles call graph order and recursion, unions explicit private effects with inferred effects, and keeps closure creation effect-free until invocation. Public functions must declare effects required by private callees. Cross-module effect inference remains outstanding. Added regression coverage.

### Generic trait method bound validation
- Generic trait method bounds now participate in normalized signature conformance, validate trait existence and argument arity, detect duplicate parameterized bounds, and propagate declared proofs into implementation method bodies. Method-level generic arguments may reference later method parameters. Enclosing trait/implementation generic references are diagnosed with E2122 pending substitution.

### Concrete instance method resolution
- Inherent and trait implementation methods are now indexed and callable on named concrete types. Inherent methods take precedence over trait methods; ambiguous trait matches and duplicate inherent definitions are diagnosed. Generic implementation arguments and bounds are resolved from the receiver, generic method arguments are inferred, and private method effects are propagated into method signatures. Trait-object/static/imported method dispatch remains outstanding. Direct function calls, direct instance method calls, and function-value aliases now preserve inout parameter modes, require matching inout argument markers (E2132), and reject immutable/non-local inout arguments (E2133). Function-type compatibility also compares inout modes so an inout function cannot be passed as an ordinary callback.


### Direct function/method-call inout enforcement
- Call arguments now preserve an optional inout marker in the AST and parser. Direct function, instance-method, and function-value calls validate the marker against the resolved parameter mode (E2132) and require an inout argument to be a mutable local binding (E2133). Function-type compatibility rejects mismatched inout modes. Regression tests cover matching/missing markers, function and method aliases (including chained aliases), and callback incompatibility.

### Inout-aware function types
- Function-type syntax now accepts per-parameter inout markers, such as fn(inout Int) -> Int. The semantic function type retains these modes through declarations, method resolution, aliases, and generic substitutions. Function-type compatibility checks both directions, preventing an ordinary callback from being confused with an inout callback. Regression coverage includes accepted matching callbacks and rejected mismatches.

\n### Enclosing generic substitution in trait method bounds\n- Generic trait-method bounds can now refer to enclosing trait parameters and implementation parameters. Enclosing type arguments are substituted inside bound type syntax before conformance checks and method-call proof checks. Positive and negative tests cover matching and mismatched trait arguments, plus inherent generic implementation methods.\n
\n### Object-safe trait method dispatch\n- Dynamic trait-object values now resolve object-safe instance methods through the declared trait signature. The receiver parameter is removed from the callable type, method effects and inout modes are preserved, and method values can be aliased without losing their call contract. Unknown trait-object members report E2093.\n
\n### Static associated functions\n- Inherent implementations can expose associated functions without an implicit receiver. Calls use TypeName.function(...); generic function parameters are inferred from arguments, and unknown static members report E2135. Generic implementation blocks whose type parameters cannot be inferred from a static receiver remain unsupported.\n

### Phase 2 semantic checkpoint

- External function declarations are now indexed as callable signatures, with parameter and return-type validation at call sites and duplicate-name diagnostics. This is semantic signature support only; it does not link or execute foreign code or establish the unsafe/native ABI boundary.
- Expanded optional/fallible propagation regression coverage for conditional branches, incompatible payload types, and contextually typed lambda boundaries.


### External native capability boundary
- External function signatures now require the `native` capability at call sites. Public callers must declare it; private functions infer it through the existing effect analysis. Added positive and negative regression coverage. This is not an unsafe-block or ABI implementation and does not link or execute foreign code.
- Private callers infer `native` through external calls, and external function-value aliases retain the same effect requirement.


### Project imports and explicit native unsafe boundary
- Added `check_project` for named multi-module analysis, including aliased public function calls/function values, generic imported functions, import visibility, missing-module and duplicate-alias diagnostics, and imported capability checking.
- External function calls now require both `native` and an explicit lexical `unsafe` block; function aliases retain the requirement, while unsafe scope does not leak into deferred closures.
- Added project-import and unsafe-boundary regression coverage. Full Windows workspace suite: 329 tests (4 diagnostics, 271 semantic, 54 syntax).


### Fallible catch and typed error validation
- Added parser and semantic support for `value catch err { ... }`, including scoped `Error` bindings, expected result inference, branch type checks, and terminating handler paths.
- `fail` now accepts only `Str` or `Error` inside fallible functions; optional types accept `none`. Added positive and negative parser/semantic tests.
- Full Windows workspace test suite: 344 tests (4 diagnostics, 283 semantic, 57 syntax).
- Project module graph checking now reports circular imports with E2143 and the detected cycle path.


### Typed unsafe-call metadata
- Replaced the internal pseudo-capability marker with a dedicated function-type unsafe-call property. It propagates through aliases/imports/substitution, remains distinct from `native`, and participates in callback compatibility.
- The new regression rejects treating an external unsafe function pointer as an ordinary safe callback.


### Phase 2 acceptance gate complete
- Completed the Phase 2 semantic analysis gate for types, traits, generics, pattern exhaustiveness, capabilities/effects, project-level public function imports, external unsafe boundaries, and fallible error handling.
- Final local Windows verification: 346 workspace tests (4 diagnostics, 285 semantic, 57 syntax); formatting, workspace check, semantic Clippy with warnings denied, diff check, targeted secret scan, and stub scan passed.
- Phase 3 (IR/interpreter/runtime) has not started.


### CI workflow repair
- Replaced the obsolete Phase 1 snapshot reconstruction/promotion workflow with read-only validation of the current workspace. It runs formatting, workspace check/tests, semantic Clippy, whitespace checks, and targeted secret scanning.
- Removed write permission and automatic source promotion; CI now validates the committed repository rather than reconstructing and copying an old source snapshot.
