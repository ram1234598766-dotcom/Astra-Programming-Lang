//! Narrow, isolated C ABI adapter for Astra's optional native FFI feature.
//!
//! This is the only workspace crate permitted to contain unsafe code. It accepts
//! absolute library paths only, exposes no pointers to Astra values, and supports
//! only signed 64-bit integers, 64-bit floats, canonical 8-bit booleans, and Unit
//! results. Foreign code must obey the C ABI and must not unwind across the boundary.

#![allow(unsafe_code)]

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiType {
    Int,
    Float,
    Bool,
    Unit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AbiValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Unit,
}

fn validate_arguments(
    symbol: &str,
    parameter_types: &[AbiType],
    arguments: &[AbiValue],
) -> Result<(), String> {
    if parameter_types.len() != arguments.len() {
        return Err(format!(
            "native FFI call to '{symbol}' received {} arguments but the declaration requires {}",
            arguments.len(),
            parameter_types.len()
        ));
    }
    for (index, (expected, actual)) in parameter_types.iter().zip(arguments).enumerate() {
        let matches = matches!(
            (expected, actual),
            (AbiType::Int, AbiValue::Int(_))
                | (AbiType::Float, AbiValue::Float(_))
                | (AbiType::Bool, AbiValue::Bool(_))
        );
        if !matches {
            return Err(format!(
                "native FFI argument {index} to '{symbol}' does not match its declared ABI type"
            ));
        }
    }
    Ok(())
}

#[cfg(feature = "native-ffi")]
unsafe fn invoke(
    address: *mut std::ffi::c_void,
    symbol: &str,
    parameter_types: &[AbiType],
    result_type: AbiType,
    arguments: &[AbiValue],
) -> Result<AbiValue, String> {
    use libffi::{
        high::CodePtr,
        middle::{Cif, Type, arg},
    };

    validate_arguments(symbol, parameter_types, arguments)?;
    let ffi_parameter_types = parameter_types
        .iter()
        .map(|ty| match ty {
            AbiType::Int => Type::i64(),
            AbiType::Float => Type::f64(),
            AbiType::Bool => Type::u8(),
            AbiType::Unit => unreachable!("Unit is not a valid C ABI parameter"),
        })
        .collect::<Vec<_>>();
    let ffi_result_type = match result_type {
        AbiType::Int => Type::i64(),
        AbiType::Float => Type::f64(),
        AbiType::Bool => Type::u8(),
        AbiType::Unit => Type::void(),
    };
    let cif = Cif::try_new(ffi_parameter_types, ffi_result_type)
        .map_err(|error| format!("could not prepare C ABI call for '{symbol}': {error:?}"))?;

    // Keep canonical bool bytes alive for the complete call; Arg stores borrowed
    // pointers to the backing values and libffi consumes them synchronously.
    let bool_arguments = arguments
        .iter()
        .filter_map(|argument| match argument {
            AbiValue::Bool(value) => Some(u8::from(*value)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut bool_index = 0;
    let ffi_arguments = arguments
        .iter()
        .map(|argument| match argument {
            AbiValue::Int(value) => arg(value),
            AbiValue::Float(value) => arg(value),
            AbiValue::Bool(_) => {
                let value = &bool_arguments[bool_index];
                bool_index += 1;
                arg(value)
            }
            AbiValue::Unit => unreachable!("Unit is not a valid C ABI argument"),
        })
        .collect::<Vec<_>>();

    let function = CodePtr(address);
    let result = unsafe {
        match result_type {
            AbiType::Int => AbiValue::Int(cif.call::<i64>(function, &ffi_arguments)),
            AbiType::Float => AbiValue::Float(cif.call::<f64>(function, &ffi_arguments)),
            AbiType::Bool => AbiValue::Bool(cif.call::<u8>(function, &ffi_arguments) != 0),
            AbiType::Unit => {
                cif.call::<()>(function, &ffi_arguments);
                AbiValue::Unit
            }
        }
    };
    Ok(result)
}

#[cfg(feature = "native-ffi")]
#[doc(hidden)]
#[must_use]
pub fn test_fixture_path() -> &'static Path {
    Path::new(env!("ASTRA_FFI_FIXTURE_PATH"))
}

/// Invoke a fixed-signature C ABI symbol from an explicitly named native library.
///
/// # Errors
/// Returns an error for invalid paths, missing symbols, unsupported signatures, or loader failures.
#[cfg(feature = "native-ffi")]
pub fn call(
    library_path: &Path,
    symbol: &str,
    parameter_types: &[AbiType],
    result_type: AbiType,
    arguments: &[AbiValue],
) -> Result<AbiValue, String> {
    use libloading::Library;
    use std::ffi::{CString, c_void};

    if !library_path.is_absolute() {
        return Err(format!(
            "native FFI requires an absolute library path; received '{}'",
            library_path.display()
        ));
    }
    if symbol.is_empty() {
        return Err("native FFI symbol name must not be empty".to_owned());
    }
    validate_arguments(symbol, parameter_types, arguments)?;
    let symbol_name = CString::new(symbol)
        .map_err(|_| "native FFI symbol name contains a NUL byte".to_owned())?;
    let library = unsafe { Library::new(library_path) }.map_err(|error| {
        format!(
            "could not load native library '{}': {error}",
            library_path.display()
        )
    })?;
    let function: unsafe extern "C" fn() = unsafe {
        *library
            .get::<unsafe extern "C" fn()>(symbol_name.as_bytes())
            .map_err(|error| format!("could not resolve native symbol '{symbol}': {error}"))?
    };

    // Keep the Library alive until the synchronous call completes.
    let result = unsafe {
        invoke(
            function as *mut c_void,
            symbol,
            parameter_types,
            result_type,
            arguments,
        )
    };
    drop(library);
    result
}

/// Stub used when the optional native FFI feature is disabled.
///
/// # Errors
/// Always returns an actionable error explaining that `native-ffi` is required.
#[cfg(not(feature = "native-ffi"))]
pub fn call(
    _library_path: &Path,
    symbol: &str,
    _parameter_types: &[AbiType],
    _result_type: AbiType,
    _arguments: &[AbiValue],
) -> Result<AbiValue, String> {
    if !_library_path.is_absolute() {
        return Err(format!(
            "native FFI requires an absolute library path; received '{}'",
            _library_path.display()
        ));
    }
    if symbol.is_empty() {
        return Err("native FFI symbol name must not be empty".to_owned());
    }
    validate_arguments(symbol, _parameter_types, _arguments)?;
    Err(format!(
        "foreign function '{symbol}' requires Astra to be built with the optional `native-ffi` feature"
    ))
}

#[cfg(test)]
mod tests {
    use super::{AbiType, AbiValue, call};
    use std::path::Path;

    #[cfg(feature = "native-ffi")]
    #[test]
    fn loads_and_calls_absolute_native_library_fixture() {
        let library = Path::new(env!("ASTRA_FFI_FIXTURE_PATH"));
        assert_eq!(
            call(
                library,
                "astra_ffi_add",
                &[AbiType::Int, AbiType::Int],
                AbiType::Int,
                &[AbiValue::Int(20), AbiValue::Int(22)]
            ),
            Ok(AbiValue::Int(42))
        );
        assert_eq!(
            call(
                library,
                "astra_ffi_multiply",
                &[AbiType::Float, AbiType::Float],
                AbiType::Float,
                &[AbiValue::Float(2.5), AbiValue::Float(4.0)]
            ),
            Ok(AbiValue::Float(10.0))
        );
        assert_eq!(
            call(
                library,
                "astra_ffi_bool",
                &[AbiType::Bool],
                AbiType::Bool,
                &[AbiValue::Bool(true)]
            ),
            Ok(AbiValue::Bool(true))
        );
        assert_eq!(
            call(library, "astra_ffi_reset", &[], AbiType::Unit, &[]),
            Ok(AbiValue::Unit)
        );
    }

    #[test]
    fn rejects_relative_library_paths_before_loading() {
        let error = call(Path::new("relative.dll"), "sample", &[], AbiType::Unit, &[])
            .expect_err("relative library paths must be rejected");
        assert!(error.contains("absolute library path"));
    }

    #[test]
    fn rejects_argument_count_mismatch_before_loading() {
        let library = std::env::temp_dir().join("sample.dll");
        let error = call(&library, "sample", &[AbiType::Int], AbiType::Int, &[])
            .expect_err("wrong arity must be rejected before loading");
        assert!(error.contains("received 0 arguments"));
    }

    #[test]
    fn rejects_argument_type_mismatch_before_loading() {
        let library = std::env::temp_dir().join("sample.dll");
        let error = call(
            &library,
            "sample",
            &[AbiType::Int],
            AbiType::Int,
            &[AbiValue::Bool(true)],
        )
        .expect_err("wrong argument types must be rejected before loading");
        assert!(error.contains("argument 0"));
    }
}

#[cfg(all(test, feature = "native-ffi"))]
mod native_tests {
    use super::{AbiType, AbiValue, invoke};
    use std::ffi::c_void;

    unsafe extern "C" fn add(left: i64, right: i64) -> i64 {
        left + right
    }

    unsafe extern "C" fn multiply(left: f64, right: f64) -> f64 {
        left * right
    }

    unsafe extern "C" fn bool_roundtrip(value: u8) -> u8 {
        if value == 0 { 0 } else { 7 }
    }

    unsafe extern "C" fn reset() {}

    #[test]
    fn invokes_fixed_scalar_c_abi_signatures() {
        let int_result = unsafe {
            invoke(
                add as *mut c_void,
                "add",
                &[AbiType::Int, AbiType::Int],
                AbiType::Int,
                &[AbiValue::Int(19), AbiValue::Int(23)],
            )
        }
        .expect("i64 C call should succeed");
        assert_eq!(int_result, AbiValue::Int(42));

        let float_result = unsafe {
            invoke(
                multiply as *mut c_void,
                "multiply",
                &[AbiType::Float, AbiType::Float],
                AbiType::Float,
                &[AbiValue::Float(2.5), AbiValue::Float(4.0)],
            )
        }
        .expect("f64 C call should succeed");
        assert_eq!(float_result, AbiValue::Float(10.0));

        let bool_result = unsafe {
            invoke(
                bool_roundtrip as *mut c_void,
                "bool_roundtrip",
                &[AbiType::Bool],
                AbiType::Bool,
                &[AbiValue::Bool(true)],
            )
        }
        .expect("uint8_t bool C call should succeed");
        assert_eq!(bool_result, AbiValue::Bool(true));

        let unit_result = unsafe { invoke(reset as *mut c_void, "reset", &[], AbiType::Unit, &[]) }
            .expect("void C call should succeed");
        assert_eq!(unit_result, AbiValue::Unit);
    }
}
