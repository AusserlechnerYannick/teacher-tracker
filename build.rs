// `#[cfg(handy)]` gilt für Android und iPhone: helles Design und größere Tasten.
fn main() {
    println!("cargo:rustc-check-cfg=cfg(handy)");
    let ziel = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if ["android", "ios"].contains(&ziel.as_str()) {
        println!("cargo:rustc-cfg=handy");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
