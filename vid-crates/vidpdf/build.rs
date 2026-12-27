//! Compiles the C side and links the libraries made by vid-tools/vid-build-pdf.sh.

use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // vid is made for the Kindle on a Mac or on a Linux machine, and tested on that as well.
    let is = |what: &str, value: &str| std::env::var(what).is_ok_and(|is| is == value);
    let machine = match (is("CARGO_CFG_TARGET_OS", "macos"), is("CARGO_CFG_TARGET_ENV", "gnu")) {
        (true, _) => "mac",
        (_, true) => "linux",
        _ => "kindle",
    };
    let libraries = root.join("vid-target/vidpdf").join(machine);
    let library = libraries.join("libvidpdf.a");
    assert!(library.exists(), "vidpdf is not built: run vid-tools/vid-build-pdf.sh {machine}");
    cc::Build::new()
        .file("src/vidpdf.c")
        .include(root.join("vid-downloads/vidpdf/include"))
        .warnings_into_errors(true)
        .compile("vidpdf_layer");
    println!("cargo:rustc-link-search=native={}", libraries.display());
    println!("cargo:rustc-link-lib=static=vidpdf");
    println!("cargo:rustc-link-lib=static=vidpdf-third");
    println!("cargo:rerun-if-changed=src/vidpdf.c");
    println!("cargo:rerun-if-changed={}", library.display());
}
