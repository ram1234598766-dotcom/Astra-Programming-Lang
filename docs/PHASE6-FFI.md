# Phase 6: Native C FFI

## Scope

Astra's initial foreign-function interface is intentionally narrow. It supports only the platform C ABI with these types:

| Astra type | C type | ABI representation |
|---|---|---|
| `Int` | `int64_t` | signed 64-bit integer |
| `Float` | `double` | IEEE-754 64-bit float |
| `Bool` | `uint8_t` | 8-bit integer; false is `0`, true is `1` |
| `Unit` result | `void` | no return value |

A nonzero `uint8_t` returned for a `Bool` is normalized to `true` by the interpreter. The C function must use the same parameter order and types as its Astra declaration.

## Declaring and calling a function

```astra
extern "C" link "/absolute/path/to/libsample.so" {
    fn add(left: Int, right: Int) -> Int
    fn enabled(flag: Bool) -> Bool
    fn reset()
}

fn main() -> Int uses native {
    if unsafe { enabled(true) } {
        unsafe { add(20, 22) }
    } else {
        0
    }
}
```

The `native` capability and an `unsafe` block are required. The `link` string is an explicit library path. The interpreter currently requires an absolute path and does not search the current directory, PATH, or arbitrary writable directories.

## Building the interpreter with FFI enabled

The feature is opt-in; default builds do not enable the FFI bridge:

```powershell
cargo build -p astra-cli --features native-ffi
```

Run the program with that build. Without the feature, an attempted foreign call returns an actionable diagnostic rather than loading native code.

The bridge uses the vendored `libffi` build and `libloading`. The unsafe boundary is isolated in the `astra-ffi` crate. The library is kept loaded for the full synchronous call. Callbacks, pointer values, pointer arithmetic, ownership transfer, strings, collections, records, enums, variadics, and aggregate-by-value signatures are not supported.

## Native object output

The LLVM backend emits an external symbol declaration and a native object file. The current `astra build` command emits an object; it does not invoke a platform linker or automatically link the `link` library. Link the object with the declared native library using the platform toolchain. For example, on Linux:

```sh
clang -no-pie program.o /absolute/path/to/libsample.so \
  -Wl,-rpath,/absolute/path/to -o program
```

The LLVM backend maps Astra `Bool` (`i1`) to the C ABI's `uint8_t` (`i8`) at call boundaries. Native and interpreter FFI parity is covered by the Phase 6 validation workflow on Linux. Interpreter FFI is validated on Windows x64 and Linux x64; macOS support is deferred until its build and loader path are tested.

## Unsupported and safety-sensitive cases

- Only the C ABI is supported. No C++ exceptions or language-level panic may cross the boundary.
- `Ptr` is not a type in the current Astra language and is not introduced by this feature.
- `Str`, containers, records, enums, closures, generic functions, variadic functions, callbacks, and aggregate-by-value parameters/results are rejected.
- The interpreter requires an absolute library path. It does not perform implicit library-name search.
- Foreign functions are not available during `comptime`.
- FFI is not a sandbox. Only load libraries you trust, and do not expose untrusted native code to a process with sensitive privileges.
