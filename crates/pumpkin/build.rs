//! Select bundled resource loading when the packaging tool builds the plugin.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(forma_bundled)");
    println!("cargo::rerun-if-env-changed=FORMA_BUNDLED");
    if std::env::var_os("FORMA_BUNDLED").is_some_and(|value| value == "1") {
        println!("cargo::rustc-cfg=forma_bundled");
    }
}
