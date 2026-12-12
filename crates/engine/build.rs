fn main() {
    println!("cargo:rerun-if-env-changed=OCCT_LIB_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let path = std::env::var_os("OCCT_LIB_DIR").expect("OCCT_LIB_DIR");
        let path = std::fs::canonicalize(path).expect("canonical OCCT_LIB_DIR");
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", path.display());
    }
}
