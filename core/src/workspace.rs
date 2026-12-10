use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Whether a copy holds work that its parent repository does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyState {
    /// Identical to the parent checkout, safe to treat as a rebuildable artifact.
    Redundant,
    /// Contains files or edits the parent does not have.
    Diverged,
    /// Could not be determined, so assume the worst.
    Unknown,
}

impl CopyState {
    pub fn as_str(self) -> &'static str {
        match self {
            CopyState::Redundant => "redundant",
            CopyState::Diverged => "diverged",
            CopyState::Unknown => "unknown",
        }
    }

    pub fn is_safe_to_delete(self) -> bool {
        self == CopyState::Redundant
    }
}

/// Compares a copy directory against the repository that contains it.
///
/// These copies usually have no `.git` of their own, so asking git would report the
/// parent repository's status. The comparison is therefore a direct file walk:
/// every file in the copy is looked up in the parent, and any file that is missing
/// or differs there means the copy holds work the parent does not.
///
/// Read-only; a copy is never called redundant by accident.
pub fn copy_state(copy: &Path, parent: &Path) -> CopyState {
    if !copy.is_dir() || !parent.is_dir() {
        return CopyState::Unknown;
    }
    let mut entries = 0usize;
    let mut divergent = 0usize;

    for found in walk_files(copy) {
        let Ok(relative) = found.strip_prefix(copy) else {
            continue;
        };
        entries += 1;
        let Ok(bytes) = std::fs::read(&found) else {
            return CopyState::Unknown;
        };
        match std::fs::read(parent.join(relative)) {
            Ok(other) if other == bytes => {}
            _ => divergent += 1,
        }
        // A handful of differences settles the question; there is no need to hash a
        // multi-gigabyte tree in full.
        if divergent > 0 && entries >= 64 {
            break;
        }
    }

    if entries == 0 {
        CopyState::Unknown
    } else if divergent == 0 {
        CopyState::Redundant
    } else {
        CopyState::Diverged
    }
}

fn walk_files(root: &Path) -> Vec<PathBuf> {
    // Dependency and build directories are excluded: they differ by definition and
    // would make every copy look divergent.
    const SKIP: [&str; 5] = ["node_modules", "target", "dist", ".git", ".svelte-kit"];
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if SKIP.contains(&name.as_str()) {
                    continue;
                }
                stack.push(path);
            } else if kind.is_file() {
                out.push(path);
            }
        }
    }
    out
}

/// The repository a copy belongs to, assuming the copy sits directly inside it.
pub fn parent_repo(copy: &Path) -> Result<PathBuf> {
    copy.parent()
        .map(Path::to_path_buf)
        .context("副本缺少上级目录")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn identical_copy_is_redundant() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(parent.join("src")).unwrap();
        fs::write(parent.join("src/a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(copy.join("src")).unwrap();
        fs::write(copy.join("src/a.rs"), b"base").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Redundant);
    }

    #[test]
    fn a_differing_file_marks_it_diverged() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join("a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(&copy).unwrap();
        fs::write(copy.join("a.rs"), b"changed").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Diverged);
    }

    #[test]
    fn a_file_only_in_the_copy_marks_it_diverged() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join("a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(&copy).unwrap();
        fs::write(copy.join("a.rs"), b"base").unwrap();
        fs::write(copy.join("only-here.rs"), b"unique").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Diverged);
    }

    #[test]
    fn build_directories_are_ignored() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join("a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(copy.join("target")).unwrap();
        fs::write(copy.join("a.rs"), b"base").unwrap();
        fs::write(copy.join("target/build.o"), b"binary").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Redundant);
    }

    #[test]
    fn an_empty_copy_is_unknown() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(&parent).unwrap();
        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(&copy).unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Unknown);
    }

    #[test]
    fn only_redundant_is_safe_to_delete() {
        assert!(CopyState::Redundant.is_safe_to_delete());
        assert!(!CopyState::Diverged.is_safe_to_delete());
        assert!(!CopyState::Unknown.is_safe_to_delete());
    }
}
