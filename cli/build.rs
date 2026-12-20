use std::process::Command;

fn main() {
    for path in [
        "../scripts/version.sh",
        "../.git/HEAD",
        "../.git/refs",
        "../.git/packed-refs",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=CLEANX_BUILD_VERSION");
    println!("cargo:rerun-if-env-changed=VERSION");

    if let Ok(version) = std::env::var("CLEANX_BUILD_VERSION") {
        if !version.trim().is_empty() {
            println!("cargo:rustc-env=CLEANX_VERSION={}", version.trim());
            return;
        }
    }

    let output = Command::new("bash")
        .arg("../scripts/version.sh")
        .output()
        .expect("cannot run scripts/version.sh");
    assert!(
        output.status.success(),
        "failed to determine CleanX version"
    );
    let version = String::from_utf8(output.stdout).expect("invalid CleanX version");
    println!("cargo:rustc-env=CLEANX_VERSION={}", version.trim());
}
