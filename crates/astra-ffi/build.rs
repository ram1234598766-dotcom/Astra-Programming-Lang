use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=tests/ffi_fixture.c");
    println!("cargo:rerun-if-env-changed=CC");
    if env::var_os("CARGO_FEATURE_NATIVE_FFI").is_none() {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let target = env::var("TARGET").expect("Cargo sets TARGET");
    let source = PathBuf::from("tests/ffi_fixture.c");
    let filename: &str;
    let compiler = cc::Build::new().target(&target).get_compiler();
    let mut command = compiler.to_command();

    if target.contains("windows-msvc") {
        filename = "astra_ffi_fixture.dll";
        command
            .arg("/nologo")
            .arg("/LD")
            .arg("/O2")
            .arg(format!("/Fe{}", out_dir.join(filename).display()))
            .arg(format!(
                "/Fo{}",
                out_dir.join("astra_ffi_fixture.obj").display()
            ))
            .arg(&source)
            .arg("/link")
            .arg(format!(
                "/IMPLIB:{}",
                out_dir.join("astra_ffi_fixture.lib").display()
            ));
    } else if target.contains("apple-darwin") {
        filename = "libastra_ffi_fixture.dylib";
        command
            .arg("-dynamiclib")
            .arg("-fPIC")
            .arg("-O2")
            .arg("-o")
            .arg(out_dir.join(filename))
            .arg(&source);
    } else {
        filename = "libastra_ffi_fixture.so";
        command
            .arg("-shared")
            .arg("-fPIC")
            .arg("-O2")
            .arg("-o")
            .arg(out_dir.join(filename))
            .arg(&source);
    }
    let status = command
        .status()
        .expect("run C compiler for native FFI test fixture");
    assert!(
        status.success(),
        "C compiler failed to build the native FFI test fixture"
    );

    let library_path = out_dir.join(filename);
    assert!(
        library_path.is_file(),
        "native FFI test fixture was not produced at {}",
        library_path.display()
    );
    println!(
        "cargo:rustc-env=ASTRA_FFI_FIXTURE_PATH={}",
        library_path.display()
    );
}
