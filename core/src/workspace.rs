use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Whether a copy holds work that its parent repository does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyState {
    /// Reserved for a copy verified against a consistent filesystem snapshot.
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

const SKIP: [&str; 5] = ["node_modules", "target", "dist", ".git", ".svelte-kit"];

pub fn copy_state(copy: &Path, parent: &Path) -> CopyState {
    inspect(copy, parent).map_or(CopyState::Unknown, |(state, _)| state)
}

/// Records the important files and their parent counterparts for manual cleanup.
/// Generated trees are excluded, and the live filesystem offers no consistent
/// snapshot. Even when every comparison matches, the copy needs human review.
pub(crate) fn inspect(copy: &Path, parent: &Path) -> Result<(CopyState, String)> {
    use crate::safe_fs::FileIdentity;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    let initial = FileIdentity::of(copy)?;
    anyhow::ensure!(initial.is_directory(), "工作区副本必须是目录");
    let mut signature = blake3::Hasher::new();
    signature.update(format!("{initial:?}").as_bytes());
    let mut stack = vec![copy.to_path_buf()];
    let mut divergent = false;

    while let Some(dir) = stack.pop() {
        crate::safe_fs::ensure_no_symlink_components(&dir)?;
        let mut entries = fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let kind = entry.file_type()?;
            let relative = path.strip_prefix(copy)?;
            let raw = relative.as_os_str().as_bytes();
            signature.update(&(raw.len() as u64).to_le_bytes());
            signature.update(raw);
            if kind.is_dir() {
                signature.update(b"d");
                if !SKIP.iter().any(|name| entry.file_name() == *name) {
                    stack.push(path);
                }
            } else if kind.is_symlink() {
                signature.update(b"l");
                signature
                    .update(blake3::hash(fs::read_link(path)?.as_os_str().as_bytes()).as_bytes());
            } else if kind.is_file() {
                signature.update(b"f");
                let hash = hash_file(&path)?;
                signature.update(hash.as_bytes());
                let peer = parent.join(relative);
                let other = match fs::symlink_metadata(&peer) {
                    Ok(meta) if meta.is_file() => Some(hash_file(&peer)?),
                    Ok(_) => None,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::NotFound
                            || error.kind() == std::io::ErrorKind::NotADirectory =>
                    {
                        None
                    }
                    Err(error) => return Err(error.into()),
                };
                signature.update(&[u8::from(other.is_some())]);
                if let Some(other) = other {
                    signature.update(other.as_bytes());
                }
                divergent |= other != Some(hash);
            } else {
                anyhow::bail!("工作区包含无法核验的特殊文件: {}", path.display());
            }
        }
    }
    anyhow::ensure!(
        FileIdentity::of(copy)? == initial,
        "检查期间工作区副本发生变化"
    );
    let state = if divergent {
        CopyState::Diverged
    } else {
        CopyState::Unknown
    };
    Ok((state, signature.finalize().to_hex().to_string()))
}

fn hash_file(path: &Path) -> Result<blake3::Hash> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    crate::safe_fs::ensure_no_symlink_components(path)?;
    let before = crate::safe_fs::FileIdentity::of(path)?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    anyhow::ensure!(file.metadata()?.is_file(), "文件类型发生变化");
    let mut hash = blake3::Hasher::new();
    std::io::copy(&mut file, &mut hash)?;
    anyhow::ensure!(
        crate::safe_fs::FileIdentity::of(path)? == before,
        "检查期间文件发生变化"
    );
    Ok(hash.finalize())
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
    fn apparently_identical_copy_is_unknown() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(parent.join("src")).unwrap();
        fs::write(parent.join("src/a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(copy.join("src")).unwrap();
        fs::write(copy.join("src/a.rs"), b"base").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Unknown);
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
    fn skipped_build_directories_do_not_prove_redundancy() {
        let home = tempfile::tempdir().unwrap();
        let parent = home.path().join("repo");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join("a.rs"), b"base").unwrap();

        let copy = parent.join(".work-abc.ABCDEF12");
        fs::create_dir_all(copy.join("target")).unwrap();
        fs::write(copy.join("a.rs"), b"base").unwrap();
        fs::write(copy.join("target/build.o"), b"binary").unwrap();

        assert_eq!(copy_state(&copy, &parent), CopyState::Unknown);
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
