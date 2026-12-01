#![forbid(unsafe_code)]
#[path = "build/limits.rs"]
mod limits;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/limits.rs");
    for name in limits::NAMES {
        println!("cargo:rerun-if-env-changed={}", limits::var(name));
    }
    let out = std::path::Path::new(&std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("limits.rs");
    match limits::generated(|k| std::env::var(k).ok()) {
        Ok(text) => std::fs::write(out, text).expect("OUT_DIR is writable"),
        Err(e) => panic!("{e}"),
    }
}
