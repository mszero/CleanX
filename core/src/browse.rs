use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::model::bytes_to_mb;
use crate::paths::{home_dir, is_within, normalize_lexical};

const MAX_ENTRIES: usize = 400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub hidden: bool,
    pub bytes: u64,
    pub mb: f64,
    pub file_count: u64,
    pub dir_count: u64,
    pub hidden_file_count: u64,
    pub readable: bool,
    pub children: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseReport {
    pub path: String,
    pub name: String,
    pub parent: Option<String>,
    pub mount_point: Option<String>,
    pub bytes: u64,
    pub mb: f64,
    pub file_count: u64,
    pub dir_count: u64,
    pub hidden_file_count: u64,
    pub total_entries: u64,
    pub largest_file: Option<String>,
    pub entries: Vec<BrowseEntry>,
    pub truncated: bool,
    pub notes: Vec<String>,
    pub scanned_at: String,
}

struct Totals {
    bytes: u64,
    files: u64,
    dirs: u64,
    hidden: u64,
    largest: Option<(String, u64)>,
}

fn allocated(meta: &fs::Metadata) -> u64 {
    let blocks = meta.blocks().saturating_mul(512);
    if blocks > 0 {
        blocks.min(meta.len().max(blocks))
    } else {
        meta.len()
    }
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn walk_totals(root: &Path, totals: &mut Totals) {
    let walker = jwalk::WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .parallelism(jwalk::Parallelism::RayonNewPool(0));
    for entry in walker.into_iter().flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            totals.dirs += 1;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let size = allocated(&meta);
        totals.bytes = totals.bytes.saturating_add(size);
        totals.files += 1;
        if is_hidden(&file_name) {
            totals.hidden += 1;
        }
        let replace = totals
            .largest
            .as_ref()
            .map(|(_, current)| size > *current)
            .unwrap_or(true);
        if replace {
            totals.largest = Some((entry.path().display().to_string(), size));
        }
    }
}

fn fill_directory_totals(dirs: Vec<&mut BrowseEntry>) {
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for entry in dirs {
            handles.push(scope.spawn(move || {
                let mut child = Totals {
                    bytes: 0,
                    files: 0,
                    dirs: 0,
                    hidden: 0,
                    largest: None,
                };
                walk_totals(Path::new(&entry.path), &mut child);
                (entry, child)
            }));
        }
        for handle in handles {
            if let Ok((entry, child)) = handle.join() {
                entry.bytes = child.bytes;
                entry.mb = bytes_to_mb(child.bytes);
                entry.file_count = child.files;
                entry.dir_count = child.dirs;
                entry.hidden_file_count = child.hidden;
                entry.children = child.dirs + 1;
            }
        }
    });
}

fn mount_point(path: &Path) -> Option<String> {
    let output = std::process::Command::new("df")
        .args(["-P", &path.display().to_string()])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(5))
        .map(|value| value.to_string())
}

pub fn browse(home: &Path, target: Option<&Path>) -> Result<BrowseReport> {
    let requested = match target {
        Some(path) => path.to_path_buf(),
        None => home.to_path_buf(),
    };
    let requested = if requested.is_absolute() {
        requested
    } else {
        std::env::current_dir()?.join(requested)
    };

    if !requested.exists() {
        bail!("目录不存在: {}", requested.display());
    }
    let canonical = requested
        .canonicalize()
        .with_context(|| format!("无法解析目录 {}", requested.display()))?;
    let real_home = home
        .canonicalize()
        .unwrap_or_else(|_| normalize_lexical(home));
    let mount = Path::new("/Volumes");
    let allowed = is_within(&canonical, &real_home)
        || canonical == Path::new("/Applications")
        || is_within(&canonical, Path::new("/Applications"))
        || (is_within(&canonical, mount) && canonical != mount)
        || canonical == Path::new("/Library")
        || is_within(&canonical, Path::new("/Library"));
    if !allowed {
        bail!("仅允许浏览主目录、Applications、Library 与挂载卷内的目录");
    }
    if !canonical.is_dir() {
        bail!("目标不是目录: {}", canonical.display());
    }

    let mut totals = Totals {
        bytes: 0,
        files: 0,
        dirs: 0,
        hidden: 0,
        largest: None,
    };
    walk_totals(&canonical, &mut totals);

    let mut notes = Vec::new();
    let mut entries = Vec::new();
    let mut truncated = false;
    match fs::read_dir(&canonical) {
        Ok(read_dir) => {
            for entry in read_dir.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                let hidden = is_hidden(&name);
                let readable = if meta.is_dir() {
                    fs::read_dir(&path).is_ok()
                } else {
                    true
                };
                if meta.is_dir() {
                    entries.push(BrowseEntry {
                        name,
                        path: path.display().to_string(),
                        kind: "directory".to_string(),
                        hidden,
                        bytes: 0,
                        mb: 0.0,
                        file_count: 0,
                        dir_count: 0,
                        hidden_file_count: 0,
                        readable,
                        children: 0,
                    });
                } else if meta.is_file() {
                    let size = allocated(&meta);
                    entries.push(BrowseEntry {
                        name,
                        path: path.display().to_string(),
                        kind: "file".to_string(),
                        hidden,
                        bytes: size,
                        mb: bytes_to_mb(size),
                        file_count: 1,
                        dir_count: 0,
                        hidden_file_count: u64::from(hidden),
                        readable,
                        children: 0,
                    });
                }
            }
        }
        Err(error) => notes.push(format!("无法读取目录内容: {error}")),
    }

    fill_directory_totals(
        entries
            .iter_mut()
            .filter(|entry| entry.kind == "directory")
            .collect(),
    );

    entries.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    if entries.len() > MAX_ENTRIES {
        entries.truncate(MAX_ENTRIES);
        truncated = true;
    }

    let parent = if canonical == real_home {
        None
    } else {
        canonical
            .parent()
            .filter(|parent| is_within(parent, &real_home) || is_within(parent, mount))
            .map(|parent| parent.display().to_string())
    };

    Ok(BrowseReport {
        path: canonical.display().to_string(),
        name: canonical
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_string())
            .unwrap_or_else(|| canonical.display().to_string()),
        parent,
        mount_point: mount_point(&canonical),
        bytes: totals.bytes,
        mb: bytes_to_mb(totals.bytes),
        file_count: totals.files,
        dir_count: totals.dirs,
        hidden_file_count: totals.hidden,
        total_entries: totals.files + totals.dirs,
        largest_file: totals.largest.map(|(path, _)| path),
        entries,
        truncated,
        notes,
        scanned_at: crate::session::now_rfc3339(),
    })
}

pub fn browse_default(home: &Path) -> Result<BrowseReport> {
    browse(home, None)
}

pub fn browse_home_path(home: &Path, raw: &str) -> Result<BrowseReport> {
    let target = if raw == "~" {
        home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(raw)
    };
    browse(home, Some(&target))
}

pub fn current_home() -> Result<PathBuf> {
    home_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn counts_files_dirs_and_hidden() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("data");
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("visible.txt"), b"1234").unwrap();
        fs::write(root.join(".hidden"), b"12").unwrap();
        let mut file = fs::File::create(root.join("nested/blob.bin")).unwrap();
        file.write_all(&vec![0u8; 8192]).unwrap();

        let report = browse(home.path(), Some(&root)).unwrap();
        assert_eq!(report.file_count, 3);
        assert_eq!(report.dir_count, 1);
        assert_eq!(report.hidden_file_count, 1);
        assert!(report.bytes >= 8192);
        let nested = report
            .entries
            .iter()
            .find(|entry| entry.name == "nested")
            .unwrap();
        assert_eq!(nested.file_count, 1);
    }

    #[test]
    fn rejects_outside_home() {
        let home = tempfile::tempdir().unwrap();
        let result = browse(home.path(), Some(Path::new("/private/var")));
        assert!(result.is_err());
    }
}
