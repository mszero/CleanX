use std::{fs, path::Path, process::Command};

fn scan(home: &Path) -> u64 {
    let output = Command::new(env!("CARGO_BIN_EXE_cleanx"))
        .env("HOME", home)
        .args(["scan", "--scope", "projects", "--root"])
        .arg(home)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: cleanx_core::ScanReport = serde_json::from_slice(&output.stdout).unwrap();
    report
        .items
        .iter()
        .find(|item| item.path.ends_with("proj/node_modules"))
        .unwrap()
        .size_bytes
}

#[test]
fn an_independent_scan_recounts_offline_changes_with_an_unchanged_stamp() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let project = home.join("proj");
    let target = project.join("node_modules");
    let deep = target.join("deep");
    fs::create_dir_all(&deep).unwrap();
    fs::write(project.join("package.json"), b"{}").unwrap();
    let blob = deep.join("blob");
    fs::write(&blob, vec![42; 65_536]).unwrap();
    let first = scan(&home);
    let index = cleanx_core::size_cache::SizeIndex::load(&home);
    let stamp = cleanx_core::size_cache::stamp_of(&target).unwrap();
    assert_eq!(index.get(&target, stamp.clone()), Some(first));

    fs::write(blob, vec![42; 262_144]).unwrap();
    assert_eq!(cleanx_core::size_cache::stamp_of(&target), Some(stamp));
    assert!(scan(&home) > first);
}
