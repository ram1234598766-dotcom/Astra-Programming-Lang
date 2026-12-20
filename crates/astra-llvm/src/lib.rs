//! LLVM IR generation for the executable scalar subset of Astra.
//!
//! The backend is opt-in: the default build does not load or link LLVM.
#[cfg(feature = "llvm")]
mod backend;

#[cfg(feature = "llvm")]
pub use backend::{
    CodegenError, emit_ir, emit_ir_with_source, emit_object, emit_object_with_source,
};

/// Reports whether this build includes the LLVM backend.
#[must_use]
pub const fn is_enabled() -> bool {
    cfg!(feature = "llvm")
}
