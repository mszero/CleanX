fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/app_identity.m");
        cc::Build::new()
            .file("native/app_identity.m")
            .compile("cleanx_app_identity");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rerun-if-changed=native/metadata.h");
        println!("cargo:rerun-if-changed=native/measure.c");
        cc::Build::new()
            .file("native/measure.c")
            .compile("cleanx_metadata");
    }
}
