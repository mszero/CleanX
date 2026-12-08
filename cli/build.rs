use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-env-changed=CLEANX_BUILD_VERSION");

    if let Ok(version) = std::env::var("CLEANX_BUILD_VERSION") {
        if !version.trim().is_empty() {
            println!("cargo:rustc-env=CLEANX_VERSION={}", version.trim());
            return;
        }
    }

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let output = Command::new("git")
        .args(["describe", "--tags", "--long", "--always"])
        .current_dir(&root)
        .output();

    let version = match output {
        Ok(output) if output.status.success() => {
            derive(String::from_utf8_lossy(&output.stdout).trim())
        }
        _ => "0.1.0".to_string(),
    };
    println!("cargo:rustc-env=CLEANX_VERSION={version}");
}

fn derive(describe: &str) -> String {
    let trimmed = describe.trim_end_matches("-dirty");
    let parts: Vec<&str> = trimmed.rsplitn(3, '-').collect();
    match parts.as_slice() {
        [hash, commits, tag] if hash.starts_with('g') && commits.parse::<u32>().is_ok() => {
            bump(tag, commits.parse().unwrap_or(0))
        }
        [hash, tag] if hash.starts_with('g') => bump(tag, 0),
        [tag] => bump(tag, 0),
        _ => "0.1.0".to_string(),
    }
}

fn bump(tag: &str, commits: u32) -> String {
    let version = tag.trim_start_matches('v');
    let mut numbers: Vec<u32> = version
        .split('.')
        .filter_map(|part| part.parse::<u32>().ok())
        .collect();
    while numbers.len() < 3 {
        numbers.push(0);
    }
    numbers.truncate(3);
    numbers[2] = numbers[2].saturating_add(commits);
    format!("{}.{}.{}", numbers[0], numbers[1], numbers[2])
}
