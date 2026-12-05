// Embeds bitflow.manifest with the MSVC linker; no resource crate needed.
fn main() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bitflow.manifest");
    println!("cargo:rerun-if-changed=bitflow.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
}
