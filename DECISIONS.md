# Astra Decision Log

**Status:** Proposed decisions only; none are owner-approved yet.

| ID | Topic | Proposed decision | Reason / trade-off | Status |
|---|---|---|---|---|
| D001 | Browser I/O | Ordinary source style with compiler-generated suspension/state-machine lowering; prototype before web phase; callback API fallback. | Preserves simple source but adds major compiler complexity. | Proposed |
| D002 | Reference counts | Non-atomic task-local COW values; atomic `Shared` and cross-task handles; immutable transfer uses safe copies/freezing. | Keeps local copies fast and shared mutation explicit. | Proposed |
| D003 | Interpreter C FFI | Native-only ABI bridge (libffi-style) behind an optional feature; approve dependency first. | Supports `astra run` FFI but adds packaging and ABI complexity. | Proposed |
| D004 | LLVM distribution | Interpreter/check do not need LLVM; native/wasm build uses a pinned optional backend with installer assistance. | Avoids forcing LLVM on beginner users. | Proposed |
| D005 | LLVM/Inkwell versions | LLVM 23.1.7 with Inkwell 0.11.0 `llvm23-1`; pin exact patch in CI. | Current supported combination according to published Inkwell docs and LLVM release line. | Proposed |
| D006 | Heterogeneous trait values | Explicit `dyn Trait` object syntax and `List<dyn Trait>`. | Exposes type erasure and dynamic dispatch costs. | Proposed |
| D007 | Function effects | Capability set is part of function types: `fn(...) -> T uses ...`. | Prevents higher-order function values from hiding effects. | Proposed |
| D008 | Package majors | Permit multiple major versions under explicit aliases; one resolved version per major identity. | Reduces dependency conflicts without silently mixing types. | Proposed |
| D009 | Parser representation | Lossless token/trivia representation plus typed AST views. | Needed for formatter and LSP; plain AST loses comments/formatting. | Proposed |
| D010 | Error model | Built-in `Error`, explicit `T!`, `?` propagation; panic remains separate. | Separates expected failures from programmer errors. | Proposed |
| D011 | Public repository and license | Keep the existing public repository `ram1234598766-dotcom/Astra-Programming-Lang` and publish under the MIT License. | Preserves the existing repository and enables broad reuse with attribution and license notice. | Approved by project owner 2026-12-14 |

| D012 | Parameterized generic trait bounds | Allow trait bounds to carry type arguments (for example, T: Convert<Int>), with arguments resolved across the complete generic parameter list and exact-instantiation proof checking. | Supports generic traits without weakening trait identity; requires substitution and proof propagation through higher-order calls. | Implemented in Phase 2; proposed clarification awaiting owner review |

| D013 | Concrete instance method resolution | Prefer a matching inherent method over trait methods; resolve a unique matching trait implementation method otherwise, and diagnose multiple matches as ambiguous. Infer implementation generic arguments from the receiver and check implementation bounds at the call site. | Provides predictable method selection without trait imports or dynamic dispatch; static and trait-object dispatch remain deferred. | Implemented in Phase 2 for named concrete types |


| D014 | External-call safety boundary | External declarations require both `native` capability and a lexical `unsafe` block at invocation; aliases preserve the lexical requirement. | Separates capability authorization from explicit acknowledgement of an unsafe FFI boundary. This is semantic checking only; ABI validation and foreign execution remain future work. | Implemented in Phase 2; proposed clarification awaiting owner review |
