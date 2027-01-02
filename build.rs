fn main() {
    println!("cargo:rustc-check-cfg=cfg(sparkle)");
    println!("cargo:rerun-if-env-changed=SPARKLE_DIR");
    println!("cargo:rerun-if-changed=src/update.m");
    if let Ok(dir) = std::env::var("SPARKLE_DIR") {
        cc::Build::new()
            .file("src/update.m")
            .flag("-fobjc-arc")
            .flag(format!("-F{dir}"))
            .warnings_into_errors(true)
            .compile("update");
        println!("cargo:rustc-cfg=sparkle");
        println!("cargo:rustc-link-search=framework={dir}");
        println!("cargo:rustc-link-lib=framework=Sparkle");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
    }
}
