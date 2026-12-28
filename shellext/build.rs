fn main() {
    lbf_build::Resources { product: "LBF Hash", description: "LBF Hash Explorer extension", icon: None, manifest: false }.compile();
    // COM exports from #[no_mangle] functions: MSVC suggests PRIVATE (harmless); silence LNK4104.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
