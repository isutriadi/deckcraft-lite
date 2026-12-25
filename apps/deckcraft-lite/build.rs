//! musl has its loader functions in libc, and Rust's own musl files come without the empty `libdl.a`
//! that a full toolchain has for programs that ask for it. One of the engine's crates does, so
//! make that file here.
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "musl") {
        let dir = std::env::var_os("OUT_DIR").map(PathBuf::from).ok_or(std::io::ErrorKind::NotFound)?;
        // An archive with nothing in it.
        std::fs::write(dir.join("libdl.a"), "!<arch>\n")?;
        println!("cargo::rustc-link-search=native={}", dir.display());
    }
    Ok(())
}
