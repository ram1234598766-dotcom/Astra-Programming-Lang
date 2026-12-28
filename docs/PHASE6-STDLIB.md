# Phase 6 Standard Library Foundation

**Status:** Implemented foundation; Phase 6 acceptance is still in progress.

The first standard-library modules are embedded in the Astra CLI and loaded when a source file imports a supported `std.*` module. The modules use a reserved compiler-builtin ABI and execute in the Astra VM; they do not require the optional native FFI feature.

## Import and use

```astra
use std.prelude
use std.text
use std.csv
use std.json
use std.math

fn main() -> Int uses io.write {
    let rows = csv.parse("name,score\nAda,10")
    let name = text.trim(rows[1][0])
    let score = math.max(text.to_int(rows[1][1]), 0)
    prelude.println(text.join([name, text.from_int(score)], ":"))

    let normalized = json.parse("[3, 1, 2]")
    prelude.println(normalized)
    0
}
```

The CLI currently supports the embedded standard modules listed below. Imports use their default final path segment as the module alias (`std.text` is used as `text`); custom aliases are not yet supported. User-defined source-file module loading is a separate future feature.

## Available modules

### `std.prelude`

| Function | Signature | Behavior |
|---|---|---|
| `print` | `(Str) -> Unit` | Writes text to standard output without a newline. |
| `println` | `(Str) -> Unit` | Writes text followed by a newline. |

Both functions accept a string and require the caller to declare the §io.write§ capability; general value formatting is not part of this initial API.

### `std.text`

| Function | Signature | Behavior |
|---|---|---|
| `trim` | `(Str) -> Str` | Removes leading and trailing Unicode whitespace. |
| `split` | `(Str, Str) -> List<Str>` | Splits on a non-empty separator. |
| `join` | `(List<Str>, Str) -> Str` | Joins strings with the supplied separator. |
| `len` | `(Str) -> Int` | Counts Unicode scalar values, not bytes or grapheme clusters. |
| `includes` | `(Str, Str) -> Bool` | Tests whether the first string contains the second. |
| `to_int` | `(Str) -> Int` | Parses a signed 64-bit integer; invalid input is a runtime error. |
| `from_int` | `(Int) -> Str` | Formats a signed 64-bit integer in decimal. |

`split` rejects an empty separator rather than risking an ambiguous or surprising split.

### `std.csv`

| Function | Signature | Behavior |
|---|---|---|
| `parse` | `(Str) -> List<List<Str>>` | Parses rows and fields. |
| `stringify` | `(List<List<Str>>) -> Str` | Produces deterministic CSV text. |

The parser supports quoted fields, doubled quotes, commas inside quoted fields, embedded newlines, and CRLF record endings. Malformed quoting is a runtime error. The serializer quotes fields when required, uses LF between records, and does not append a trailing newline.

### `std.json`

| Function | Signature | Behavior |
|---|---|---|
| `parse` | `(Str) -> Str` | Validates JSON and returns compact canonical JSON text. |
| `stringify` | `(Str) -> Str` | Validates and compacts JSON text. |
| `is_valid` | `(Str) -> Bool` | Returns whether the input is valid JSON. |

**Phase 6 limitation:** JSON values are represented as canonical JSON text (`Str`), not as a dynamically typed Astra `Json` value. Object/array field access and structured JSON mutation are deferred. Serialization is deterministic for the supported JSON input; object keys are emitted in sorted order.

### `std.math`

| Function | Signature | Behavior |
|---|---|---|
| `abs` | `(Int) -> Int` | Absolute value; overflow is a runtime error. |
| `min` | `(Int, Int) -> Int` | Smaller integer. |
| `max` | `(Int, Int) -> Int` | Larger integer. |
| `clamp` | `(Int, Int, Int) -> Int` | Clamps value to inclusive minimum/maximum; minimum must not exceed maximum. |

## Runtime and backend boundary

- The CLI embeds these module sources under `crates/astra-cli/stdlib/`; users do not need to install a separate standard-library package.
- `AstraBuiltin.*` is a compiler-reserved internal ABI. It is not the C FFI and does not grant arbitrary native access.
- Standard-library built-ins run in the VM in Phase 6. The LLVM backend rejects these calls with an explicit VM-only diagnostic instead of emitting unresolved native symbols.
- C FFI remains a separate optional feature and continues to require `unsafe` plus the `native` capability.
- The standard library does not expose arbitrary filesystem, process, environment, network, database, browser, or AI access.

## Proof programs

- [Grid game](../examples/phase6-grid-game.astra) — deterministic tic-tac-toe sequence using lists, loops, text joining, and console output.
- [Data processing](../examples/phase6-data-processing.astra) — CSV parsing/serialization, text normalization, integer conversion, JSON validation/canonicalization, and test blocks.

Run both programs and their test blocks from the repository root:

```sh
cargo run -p astra-cli -- run examples/phase6-grid-game.astra
cargo run -p astra-cli -- test examples/phase6-grid-game.astra
cargo run -p astra-cli -- run examples/phase6-data-processing.astra
cargo run -p astra-cli -- test examples/phase6-data-processing.astra
```

## Deferred standard-library work

Filesystem APIs with `files.read` / `files.write` effect enforcement, time/clock APIs, structured JSON values, richer collection helpers, a testing/logging API, Python interop, and platform-specific graphics are not part of this foundation. They require separate capability, ownership, or platform contracts.
