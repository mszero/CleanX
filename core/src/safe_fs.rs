use anyhow::{bail, Context, Result};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::paths::{home_dir, is_strictly_within, normalize_lexical, refused_path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: u64,
    pub size: u64,
    pub modified_secs: i64,
    pub modified_nanos: i64,
    pub mode: u32,
    pub uid: u32,
}

impl FileIdentity {
    pub fn of(path: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(path)
            .with_context(|| format!("无法读取目标信息 {}", path.display()))?;
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
            size: meta.size(),
            modified_secs: meta.mtime(),
            modified_nanos: meta.mtime_nsec(),
            mode: meta.mode(),
            uid: meta.uid(),
        })
    }

    pub fn is_directory(&self) -> bool {
        self.mode & 0o170000 == 0o040000
    }

    pub fn is_symlink(&self) -> bool {
        self.mode & 0o170000 == 0o120000
    }
}

pub struct GuardedTarget {
    pub lexical: PathBuf,
    pub real: PathBuf,
    pub identity: FileIdentity,
    pub size_bytes: u64,
}

fn rejected_directory(path: &Path, home: &Path) -> Option<&'static str> {
    if let Some(reason) = refused_path(path, home) {
        return Some(reason);
    }
    let normalized = normalize_lexical(path);
    let protected = [
        home.join("Library/Keychains"),
        home.join(".ssh"),
        home.join(".gnupg"),
        home.join("Library/Messages"),
        home.join("Library/Mail"),
        home.join("Library/Safari"),
    ];
    protected
        .iter()
        .any(|root| normalized == *root || normalized.starts_with(root))
        .then_some("该路径属于受保护或敏感目录")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    HomeOnly,
    HomeAndApplications,
    HomeAndVolumes,
}

impl Scope {
    fn allows(self, real: &Path) -> bool {
        match self {
            Scope::HomeOnly => false,
            Scope::HomeAndApplications => {
                real == Path::new("/Applications")
                    || is_strictly_within(real, Path::new("/Applications"))
            }
            Scope::HomeAndVolumes => {
                real == Path::new("/Volumes") || is_strictly_within(real, Path::new("/Volumes"))
            }
        }
    }
}

pub fn guard(path: &Path, home: &Path, allow_volumes: bool) -> Result<GuardedTarget> {
    guard_in(
        path,
        home,
        if allow_volumes {
            Scope::HomeAndVolumes
        } else {
            Scope::HomeOnly
        },
    )
}

pub fn guard_in(path: &Path, home: &Path, scope: Scope) -> Result<GuardedTarget> {
    let lexical = normalize_lexical(path);
    if let Some(reason) = rejected_directory(&lexical, home) {
        bail!("{reason}: {}", lexical.display());
    }
    if !lexical.exists() {
        bail!("目标已不存在: {}", lexical.display());
    }

    let meta = fs::symlink_metadata(&lexical)
        .with_context(|| format!("无法读取目标信息 {}", lexical.display()))?;
    if meta.file_type().is_symlink() {
        bail!("拒绝清理符号链接本身: {}", lexical.display());
    }

    let real = lexical
        .canonicalize()
        .with_context(|| format!("无法解析真实路径 {}", lexical.display()))?;
    let real_home = home
        .canonicalize()
        .unwrap_or_else(|_| normalize_lexical(home));

    let inside_home = is_strictly_within(&real, &real_home);
    if !inside_home && !scope.allows(&real) {
        bail!("目标解析后不在允许范围内，已拒绝: {}", real.display());
    }
    if let Some(reason) = rejected_directory(&real, &real_home) {
        bail!("{reason}: {}", real.display());
    }

    if let Some(parent) = real.parent() {
        let parent_real = parent
            .canonicalize()
            .with_context(|| format!("无法解析上级目录 {}", parent.display()))?;
        if parent_real != parent {
            bail!("目标所在目录是符号链接，已拒绝: {}", lexical.display());
        }
    }

    let identity = FileIdentity::of(&real)?;
    let size_bytes = if identity.is_directory() {
        crate::size::dir_size(&real)
    } else {
        identity.size
    };

    Ok(GuardedTarget {
        lexical,
        real,
        identity,
        size_bytes,
    })
}

pub fn still_matches(target: &GuardedTarget) -> Result<()> {
    let current = FileIdentity::of(&target.real)?;
    if current != target.identity {
        bail!(
            "校验与执行之间目标发生变化（TOCTOU），已拒绝: {}",
            target.real.display()
        );
    }
    Ok(())
}

pub fn create_private_file(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("无法独占创建文件 {}", path.display()))?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

pub fn unique_sibling(target: &Path, suffix: &str) -> Result<PathBuf> {
    let parent = target.parent().context("目标缺少上级目录")?;
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("item");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let random = random_suffix();
    Ok(parent.join(format!(
        ".{name}.{}.{nanos}.{random}.{suffix}",
        std::process::id()
    )))
}

fn random_suffix() -> u64 {
    let mut bytes = [0u8; 8];
    if fs::File::open("/dev/urandom")
        .and_then(|mut source| std::io::Read::read_exact(&mut source, &mut bytes))
        .is_ok()
    {
        u64::from_le_bytes(bytes)
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0)
    }
}

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path.parent().context("目标文件缺少父目录")?;
    fs::create_dir_all(parent)?;
    let temp = unique_sibling(path, "tmp")?;
    create_private_file(&temp, contents)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(())
}

pub fn atomic_replace_with_backup(path: &Path, contents: &[u8]) -> Result<PathBuf> {
    let parent = path.parent().context("目标文件缺少父目录")?;
    fs::create_dir_all(parent)?;

    let backup = if path.exists() {
        let backup = unique_sibling(path, "backup")?;
        fs::copy(path, &backup)
            .with_context(|| format!("无法备份 {} 到 {}", path.display(), backup.display()))?;
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600))?;
        File::open(&backup)?.sync_all()?;
        Some(backup)
    } else {
        None
    };

    let temp = unique_sibling(path, "tmp")?;
    create_private_file(&temp, contents)?;

    if let Some(previous) = &backup {
        if let Err(error) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            fs::copy(previous, path).ok();
            return Err(error.into());
        }
    } else if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }

    Ok(backup.unwrap_or_default())
}

pub fn current_home() -> Result<PathBuf> {
    home_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn home() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn rejects_symlink_target() {
        let home = home();
        let real = home.path().join("real");
        fs::write(&real, b"x").unwrap();
        let link = home.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(guard(&link, home.path(), false).is_err());
    }

    #[test]
    fn rejects_target_outside_home() {
        let home = home();
        assert!(guard(Path::new("/etc/hosts"), home.path(), false).is_err());
    }

    #[test]
    fn rejects_protected_directories() {
        let home = home();
        let ssh = home.path().join(".ssh");
        fs::create_dir_all(&ssh).unwrap();
        fs::write(ssh.join("id_ed25519"), b"secret").unwrap();
        assert!(guard(&ssh.join("id_ed25519"), home.path(), false).is_err());
    }

    #[test]
    fn detects_change_between_checks() {
        let home = home();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"one").unwrap();
        let target = guard(&file, home.path(), false).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(&file, b"two").unwrap();
        assert!(still_matches(&target).is_err());
    }

    #[test]
    fn accepts_unchanged_target() {
        let home = home();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"one").unwrap();
        let target = guard(&file, home.path(), false).unwrap();
        assert!(still_matches(&target).is_ok());
    }

    #[test]
    fn private_file_is_created_exclusively() {
        let home = home();
        let path = home.path().join("state.json");
        create_private_file(&path, b"one").unwrap();
        assert!(create_private_file(&path, b"two").is_err());
        let mut text = String::new();
        File::open(&path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "one");
    }

    #[test]
    fn atomic_write_replaces_contents() {
        let home = home();
        let path = home.path().join("settings.json");
        atomic_write(&path, b"old").unwrap();
        atomic_write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn atomic_replace_keeps_backup() {
        let home = home();
        let path = home.path().join("mcp.json");
        fs::write(&path, b"original").unwrap();
        let backup = atomic_replace_with_backup(&path, b"updated").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"updated");
        assert_eq!(fs::read(&backup).unwrap(), b"original");
    }

    #[test]
    fn unique_names_do_not_collide() {
        let home = home();
        let target = home.path().join("model.gguf");
        let first = unique_sibling(&target, "tmp").unwrap();
        let second = unique_sibling(&target, "tmp").unwrap();
        assert_ne!(first, second);
    }
}

#[cfg(test)]
mod volume_tests {
    use super::*;

    #[test]
    fn applications_are_rejected_without_the_application_scope() {
        let home = tempfile::tempdir().unwrap();
        let result = guard(Path::new("/Applications/Safari.app"), home.path(), false);
        assert!(result.is_err(), "默认不允许 $HOME 之外的路径");
    }

    #[test]
    fn application_scope_accepts_applications_only() {
        let home = tempfile::tempdir().unwrap();
        let app = Path::new("/Applications/Xcode.app");
        assert!(guard_in(app, home.path(), Scope::HomeAndApplications).is_ok());
        // Safari.app is a system symlink and must stay rejected.
        assert!(guard_in(
            Path::new("/Applications/Safari.app"),
            home.path(),
            Scope::HomeAndApplications
        )
        .is_err());
        assert!(guard_in(
            Path::new("/etc/hosts"),
            home.path(),
            Scope::HomeAndApplications
        )
        .is_err());
        assert!(guard_in(
            Path::new("/System"),
            home.path(),
            Scope::HomeAndApplications
        )
        .is_err());
    }
}
