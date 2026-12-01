fn main() {
    // gpui-kit's gpui-fast backend leaves the Windows manifest (DPI awareness,
    // common controls v6) to the host; without it the app fails to start.
    println!("cargo:rerun-if-changed=forge.manifest");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        let dir = std::env::var("CARGO_MANIFEST_DIR").expect("set by Cargo");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{dir}/forge.manifest");
    }
}
