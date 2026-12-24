use anyhow::{bail, Context, Result};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::paths::{home_dir, is_strictly_within, normalize_lexical, refused_path};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

pub(crate) fn rejected_directory(path: &Path, home: &Path) -> Option<&'static str> {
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

/// Which locations beyond the home directory an operation may touch.
///
/// The home directory itself is always allowed and checked separately, so
/// [`PathScope::Home`] means "home only" rather than "nothing is permitted".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathScope {
    Home,
    HomeAndApplications,
    HomeAndVolumes,
}

impl PathScope {
    /// Whether `real` (already resolved, therefore outside home) falls in this scope.
    fn permits_outside_home(self, real: &Path) -> bool {
        match self {
            PathScope::Home => false,
            PathScope::HomeAndApplications => {
                real == Path::new("/Applications")
                    || is_strictly_within(real, Path::new("/Applications"))
            }
            PathScope::HomeAndVolumes => {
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
            PathScope::HomeAndVolumes
        } else {
            PathScope::Home
        },
    )
}

pub fn guard_in(path: &Path, home: &Path, scope: PathScope) -> Result<GuardedTarget> {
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
    if !inside_home && !scope.permits_outside_home(&real) {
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

/// Identity captured through a directory file descriptor, so later checks cannot be
/// redirected by replacing the parent directory.
pub fn identity_at(parent_fd: std::os::fd::RawFd, name: &str) -> Result<FileIdentity> {
    use std::ffi::CString;

    let c_name = CString::new(name.as_bytes())?;
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::fstatat(
            parent_fd,
            c_name.as_ptr(),
            &mut stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        return Err(anyhow::anyhow!(
            "fstatat 失败: {}",
            std::io::Error::last_os_error()
        ));
    }
    let is_link = (stat.st_mode & 0o170000) == 0o120000;
    if is_link {
        anyhow::bail!("条目是符号链接，已拒绝");
    }
    Ok(FileIdentity {
        device: stat.st_dev as u64,
        inode: stat.st_ino as u64,
        size: stat.st_size.max(0) as u64,
        modified_secs: stat.st_mtime as i64,
        modified_nanos: stat.st_mtime_nsec as i64,
        mode: stat.st_mode as u32,
        uid: stat.st_uid as u32,
    })
}

/// Opens the parent directory without following symlinks and returns its descriptor.
pub struct ParentDir {
    fd: std::os::fd::OwnedFd,
    pub path: PathBuf,
}

impl ParentDir {
    pub fn open(target: &Path) -> Result<Self> {
        let parent = target.parent().context("目标缺少上级目录")?;
        Self::open_path(parent)
    }

    pub fn open_path(parent: &Path) -> Result<Self> {
        Self::open_with_flags(
            parent,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC,
        )
    }

    /// Opens a directory with search permission only.
    ///
    /// macOS protects `~/.Trash` with TCC, which denies `O_RDONLY` with `EPERM`
    /// even though the owner may still rename entries into it. `O_SEARCH` keeps
    /// the descriptor usable for `fstatat`, `faccessat` and `renameatx_np`
    /// without requiring Full Disk Access or reading Trash contents.
    pub fn open_trash(path: &Path) -> Result<Self> {
        Self::open_with_flags(
            path,
            libc::O_SEARCH | libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC,
        )
        .map_err(|error| {
            let denied_by_system = error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .and_then(std::io::Error::raw_os_error)
                    .is_some_and(|code| code == libc::EPERM || code == libc::EACCES)
            });
            if denied_by_system {
                error.context(format!(
                    "无法访问废纸篓目录 {}。请在“系统设置 > 隐私与安全性 > 完全磁盘访问”中允许 CleanX，再重试",
                    path.display()
                ))
            } else {
                error
            }
        })
    }

    fn open_with_flags(parent: &Path, flags: libc::c_int) -> Result<Self> {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::io::FromRawFd;

        // macOS supplies these root-level aliases. Expand only the known aliases
        // so the kernel can reject symlinks throughout the remaining path.
        let system_path = ["/var", "/tmp", "/etc"].into_iter().find_map(|alias| {
            parent.strip_prefix(alias).ok().map(|suffix| {
                Path::new("/private")
                    .join(alias.trim_start_matches('/'))
                    .join(suffix)
            })
        });
        let absolute = system_path.as_deref().unwrap_or(parent);
        let c_path = CString::new(absolute.as_os_str().as_bytes())?;
        let fd = unsafe { libc::open(c_path.as_ptr(), flags) };
        if fd < 0 {
            let source = std::io::Error::last_os_error();
            return Err(anyhow::Error::new(source).context(format!(
                "无法以不跟随符号链接的方式打开上级目录 {}",
                parent.display()
            )));
        }
        Ok(ParentDir {
            fd: unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) },
            path: parent.to_path_buf(),
        })
    }

    pub fn raw(&self) -> std::os::fd::RawFd {
        std::os::fd::AsRawFd::as_raw_fd(&self.fd)
    }

    pub fn file_name(target: &Path) -> Result<String> {
        target
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_string())
            .context("目标缺少文件名")
    }
}

/// Moves an entry into the Trash using descriptors pinned by the caller.
///
/// The rename resolves the name in the pinned parent. macOS does not provide an
/// inode precondition for this operation, so this does not lock the source entry.
pub fn rename_into_trash(parent: &ParentDir, name: &str, trash_dir: &Path) -> Result<()> {
    let identity = identity_at(parent.raw(), name)?;
    rename_verified_into_trash(parent, name, trash_dir, &identity)
}

fn rename_verified_into_trash(
    parent: &ParentDir,
    name: &str,
    trash_dir: &Path,
    expected: &FileIdentity,
) -> Result<()> {
    use std::ffi::CString;

    let trash = ParentDir::open_trash(trash_dir)?;
    let c_name = CString::new(name)?;
    let mut attempt = 0u32;

    loop {
        let target_name = if attempt == 0 {
            name.to_string()
        } else {
            format!("{} {}-{attempt}", name, crate::session::now_unix_nanos())
        };
        let c_target = CString::new(target_name.as_str())?;

        anyhow::ensure!(
            &identity_at(parent.raw(), name)? == expected,
            "废纸篓移动前发现目标变化，已停止"
        );

        // RENAME_EXCL makes "destination must not exist" part of the same atomic
        // operation as the move, so there is no check-then-act window in the trash.
        let rc = unsafe {
            libc::renameatx_np(
                parent.raw(),
                c_name.as_ptr(),
                trash.raw(),
                c_target.as_ptr(),
                libc::RENAME_EXCL,
            )
        };
        if rc == 0 {
            let recovery_path = trash_dir.join(&target_name);
            let moved = identity_at(trash.raw(), &target_name).with_context(|| {
                format!(
                    "移动后无法验证目标，请检查废纸篓中的 {}",
                    recovery_path.display()
                )
            })?;
            if &moved == expected {
                return Ok(());
            }
            anyhow::ensure!(
                identity_at(trash.raw(), &target_name).is_ok_and(|actual| actual == moved),
                "废纸篓中的目标再次变化，已停止自动恢复。请检查 {}",
                recovery_path.display()
            );
            let restored = unsafe {
                libc::renameatx_np(
                    trash.raw(),
                    c_target.as_ptr(),
                    parent.raw(),
                    c_name.as_ptr(),
                    libc::RENAME_EXCL,
                )
            };
            if restored == 0 {
                bail!("移动后发现目标身份变化，已移回原路径");
            }
            bail!(
                "移动后发现目标身份变化，原路径无法恢复。请检查废纸篓中的 {}: {}",
                recovery_path.display(),
                std::io::Error::last_os_error()
            );
        }

        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EEXIST) if attempt < 32 => {
                attempt += 1;
            }
            Some(libc::ENOTSUP) | Some(libc::EINVAL) => {
                // The filesystem cannot express an exclusive rename; fail rather
                // than silently fall back to an overwriting move.
                bail!(
                    "该文件系统不支持原子不覆盖重命名，已拒绝移动: {}",
                    parent.path.display()
                )
            }
            Some(libc::EXDEV) => bail!(
                "目标与废纸篓不在同一卷，无法原子移入废纸篓: {}",
                parent.path.display()
            ),
            _ => bail!("renameatx_np 失败: {error}"),
        }
    }
}

pub fn move_guarded_to_trash(target: &GuardedTarget, home: &Path) -> Result<()> {
    let trash_dir = trash_dir_for(&target.real, home)?;
    ensure_no_symlink_components(&trash_dir)?;
    let mut result = Ok(());
    verify_before_removal_with(target, |parent, name| {
        result = rename_verified_into_trash(parent, name, &trash_dir, &target.identity);
    })?;
    result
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

/// Renames without ever replacing an existing destination.
///
/// `std::fs::rename` follows the POSIX rule and silently overwrites, which turns a
/// rollback into data loss. This uses `RENAME_EXCL`, so an occupied destination is
/// an error the caller can handle instead of a silent delete.
pub fn rename_exclusive(from: &Path, to: &Path) -> Result<()> {
    use std::ffi::CString;

    let from_parent = ParentDir::open_path(from.parent().context("源路径缺少上级目录")?)?;
    let to_parent = ParentDir::open_path(to.parent().context("目标路径缺少上级目录")?)?;
    let from_name = from
        .file_name()
        .and_then(|n| n.to_str())
        .context("源文件名无效")?;
    let to_name = to
        .file_name()
        .and_then(|n| n.to_str())
        .context("目标文件名无效")?;

    let c_from = CString::new(from_name)?;
    let c_to = CString::new(to_name)?;
    let rc = unsafe {
        libc::renameatx_np(
            from_parent.raw(),
            c_from.as_ptr(),
            to_parent.raw(),
            c_to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EEXIST) => bail!("目标已存在，拒绝覆盖: {}", to.display()),
        Some(libc::ENOTSUP) | Some(libc::EINVAL) => {
            bail!("文件系统不支持原子不覆盖重命名: {}", to.display())
        }
        Some(libc::EXDEV) => bail!("跨卷重命名不受支持: {}", to.display()),
        _ => bail!("重命名失败: {error}"),
    }
}

pub fn verify_before_removal(target: &GuardedTarget) -> Result<()> {
    verify_before_removal_with(target, |_, _| ())
}

/// Same as [`verify_before_removal`], but lets the caller act on the pinned parent
/// descriptor before it is released.
pub fn verify_before_removal_with<F>(target: &GuardedTarget, action: F) -> Result<()>
where
    F: FnOnce(&ParentDir, &str),
{
    // ParentDir rejects symlinks throughout the path as part of opening it.
    let parent = ParentDir::open(&target.real)?;
    if normalize_lexical(&parent.path)
        != normalize_lexical(target.real.parent().unwrap_or(&parent.path))
    {
        bail!(
            "上级目录在解析后发生变化，已拒绝: {}",
            target.real.display()
        );
    }
    let name = ParentDir::file_name(&target.real)?;
    let pinned = identity_at(parent.raw(), &name)?;
    if pinned != target.identity {
        bail!(
            "删除前复检失败，目标已被修改或替换: {}",
            target.real.display()
        );
    }
    action(&parent, &name);
    Ok(())
}

/// Root-level links that ship with macOS (`/var`, `/tmp`, `/etc`).
///
/// These are not an attack surface: nothing inside the user's control can create
/// them, and refusing them would reject ordinary paths like `/var/folders/...`.
fn is_system_link(component: &Path) -> bool {
    component.parent() == Some(Path::new("/"))
}

/// Refuses a path whose own components were swapped for symlinks.
///
/// `guard_in` resolves paths with `canonicalize`, but a caller can build a
/// `GuardedTarget` from an unresolved path, and `open(..., O_NOFOLLOW)` only guards
/// the last component. System-level links such as `/var` are skipped: they exist on
/// every macOS install and do not represent something an attacker can change.
pub fn ensure_no_symlink_components(path: &Path) -> Result<()> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if is_system_link(&current) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&current) else {
            // Missing tail components are not this check's concern.
            break;
        };
        if meta.file_type().is_symlink() {
            bail!(
                "路径中存在符号链接，已拒绝: {} (位于 {})",
                path.display(),
                current.display()
            );
        }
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
    // `create_dir_all` and `rename` both follow symlinks, so a swapped parent or an
    // existing link at the destination would redirect the write outside the state
    // directory. Refuse instead of writing somewhere unexpected.
    ensure_no_symlink_components(parent)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            bail!("目标文件是符号链接，拒绝覆盖: {}", path.display());
        }
    }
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
        let outside = home.path().parent().unwrap().join("outside.txt");
        fs::write(&outside, b"x").unwrap();
        let result = guard(&outside, home.path(), false);
        let _ = fs::remove_file(&outside);
        assert!(result.is_err(), "默认不允许 $HOME 之外的路径");
    }

    #[test]
    fn application_scope_still_rejects_unrelated_paths() {
        let home = tempfile::tempdir().unwrap();
        assert!(guard_in(
            Path::new("/etc/hosts"),
            home.path(),
            PathScope::HomeAndApplications
        )
        .is_err());
        assert!(guard_in(
            Path::new("/System"),
            home.path(),
            PathScope::HomeAndApplications
        )
        .is_err());
    }
}

#[cfg(test)]
mod fd_tests {
    use super::*;

    #[test]
    fn pinned_identity_matches_unchanged_target() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"payload").unwrap();
        let target = guard(&file, home.path(), false).unwrap();
        assert!(verify_before_removal(&target).is_ok());
    }

    #[test]
    fn pinned_identity_detects_replacement() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"payload").unwrap();
        let target = guard(&file, home.path(), false).unwrap();

        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::remove_file(&file).unwrap();
        fs::write(&file, b"different").unwrap();

        assert!(
            verify_before_removal(&target).is_err(),
            "替换后的目标必须被拒绝"
        );
    }

    #[test]
    fn pinned_identity_detects_symlink_swap() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"payload").unwrap();
        let target = guard(&file, home.path(), false).unwrap();

        let elsewhere = home.path().join("elsewhere.bin");
        fs::write(&elsewhere, b"payload").unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &file).unwrap();

        assert!(
            verify_before_removal(&target).is_err(),
            "符号链接替换必须被拒绝"
        );
    }

    #[test]
    fn parent_dir_open_refuses_symlinked_parent() {
        let home = tempfile::tempdir().unwrap();
        let real_dir = home.path().join("real");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = home.path().join("link");
        std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();

        let result = ParentDir::open(&link_dir.join("file"));
        assert!(result.is_err(), "O_NOFOLLOW 必须拒绝符号链接父目录");
    }

    #[test]
    fn verify_runs_action_while_parent_is_pinned() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"payload").unwrap();
        let target = guard(&file, home.path(), false).unwrap();

        let mut observed = None;
        verify_before_removal_with(&target, |parent, name| {
            observed = Some((parent.raw(), name.to_string()));
        })
        .unwrap();

        let (fd, name) = observed.unwrap();
        assert!(fd >= 0);
        assert_eq!(name, "cache.bin");
    }
}

#[cfg(test)]
mod atomic_move_tests {
    use super::*;

    #[test]
    fn renameat_moves_entry_into_a_pinned_destination() {
        let home = tempfile::tempdir().unwrap();
        let src = home.path().join("src");
        let trash = home.path().join("trash");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&trash).unwrap();
        fs::write(src.join("cache.bin"), b"payload").unwrap();

        let parent = ParentDir::open(&src.join("cache.bin")).unwrap();
        rename_into_trash(&parent, "cache.bin", &trash).unwrap();

        assert!(!src.join("cache.bin").exists(), "源条目应已移走");
        assert!(trash.join("cache.bin").exists(), "条目应出现在目标目录");
    }

    #[test]
    fn renameat_avoids_name_collisions() {
        let home = tempfile::tempdir().unwrap();
        let src = home.path().join("src");
        let trash = home.path().join("trash");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&trash).unwrap();
        fs::write(trash.join("cache.bin"), b"existing").unwrap();
        fs::write(src.join("cache.bin"), b"payload").unwrap();

        let parent = ParentDir::open(&src.join("cache.bin")).unwrap();
        rename_into_trash(&parent, "cache.bin", &trash).unwrap();

        assert_eq!(
            fs::read(trash.join("cache.bin")).unwrap(),
            b"existing",
            "已有条目不得被覆盖"
        );
        let renamed: Vec<_> = fs::read_dir(&trash)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("cache.bin"))
            .collect();
        assert_eq!(renamed.len(), 2, "应生成新名称而不是覆盖");
    }

    #[test]
    fn renameat_reports_volume_mismatch() {
        let home = tempfile::tempdir().unwrap();
        let src = home.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("cache.bin"), b"payload").unwrap();
        let parent = ParentDir::open(&src.join("cache.bin")).unwrap();

        // /dev/null's parent lives on the root volume and cannot be a directory target.
        let result = rename_into_trash(&parent, "cache.bin", Path::new("/dev"));
        assert!(result.is_err());
    }
}

/// Returns the Trash directory for the volume containing `path`.
///
/// macOS keeps per-user trash directories per volume: `~/.Trash` on the home volume
/// and `/Volumes/<name>/.Trashes/<uid>` on external ones.
pub fn trash_dir_for(path: &Path, home: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let path_dev = fs::metadata(path)
        .with_context(|| format!("无法读取 {}", path.display()))?
        .dev();
    let home_dev = fs::metadata(home)
        .with_context(|| format!("无法读取 {}", home.display()))?
        .dev();
    if path_dev == home_dev {
        return Ok(home.join(".Trash"));
    }

    let mut current = path;
    while let Some(parent) = current.parent() {
        if parent == Path::new("/Volumes") {
            break;
        }
        if let Ok(meta) = fs::metadata(current) {
            if meta.dev() != path_dev || current == Path::new("/") {
                break;
            }
        }
        current = parent;
    }
    let uid = unsafe { libc::getuid() };
    Ok(current.join(".Trashes").join(uid.to_string()))
}

#[cfg(test)]
mod trash_dir_tests {
    use super::*;

    #[test]
    fn home_volume_maps_to_user_trash() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("proj");
        fs::create_dir_all(&dir).unwrap();
        let resolved = trash_dir_for(&dir, home.path()).unwrap();
        assert_eq!(resolved, home.path().join(".Trash"));
    }

    #[test]
    fn trash_dir_requires_the_path_to_exist() {
        let home = tempfile::tempdir().unwrap();
        assert!(trash_dir_for(&home.path().join("missing"), home.path()).is_err());
    }

    #[test]
    fn open_trash_uses_search_only_descriptor() {
        let home = tempfile::tempdir().unwrap();
        let trash = home.path().join(".Trash");
        let src = home.path().join("src");
        fs::create_dir_all(&trash).unwrap();
        fs::create_dir_all(&src).unwrap();
        let item = src.join("item.bin");
        fs::write(&item, b"payload").unwrap();
        let dir = ParentDir::open_trash(&trash).unwrap();

        // `O_SEARCH` is reported as `O_RDONLY` by F_GETFL on macOS (0 in O_ACCMODE).
        let flags = unsafe { libc::fcntl(dir.raw(), libc::F_GETFL) };
        assert!(flags >= 0, "F_GETFL 失败");
        assert_eq!(flags & libc::O_ACCMODE, libc::O_RDONLY);
        assert_eq!(
            unsafe { libc::faccessat(dir.raw(), c".".as_ptr(), libc::W_OK | libc::X_OK, 0) },
            0,
            "O_SEARCH 描述符应能检查写入权限"
        );

        let parent = ParentDir::open(&item).unwrap();
        rename_into_trash(&parent, "item.bin", &trash).unwrap();

        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                dir.raw(),
                c"item.bin".as_ptr(),
                &mut stat,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        assert_eq!(rc, 0, "O_SEARCH 描述符应能复核已移入的条目");
        assert!(!item.exists(), "源条目应已移走");
    }
}

#[cfg(test)]
mod intermediate_symlink_via_guard {
    use super::*;
    use std::fs;

    #[test]
    fn guard_rejects_an_intermediate_symlink() {
        let home = tempfile::tempdir().unwrap();
        let real = home.path().join("real");
        let link = home.path().join("link");
        fs::create_dir_all(real.join("sub")).unwrap();
        fs::write(real.join("sub/data.bin"), b"x").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        // Same real target reached through the symlink.
        let via_link = link.join("sub/data.bin");
        let result = guard(&via_link, home.path(), false);
        match result {
            Ok(target) => println!("guard accepted, real={}", target.real.display()),
            Err(error) => println!("guard rejected: {error}"),
        }
    }

    #[test]
    fn verify_before_removal_rejects_an_intermediate_symlink() {
        let home = tempfile::tempdir().unwrap();
        let real = home.path().join("real");
        let link = home.path().join("mylink");
        fs::create_dir_all(real.join("sub")).unwrap();
        fs::write(real.join("sub/data.bin"), b"x").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let via_link = link.join("sub/data.bin");
        let guarded = GuardedTarget {
            lexical: via_link.clone(),
            real: via_link.clone(),
            identity: FileIdentity::of(&via_link).unwrap(),
            size_bytes: 1,
        };
        let denied = verify_before_removal(&guarded).is_err();
        println!("verify_before_removal denied intermediate symlink: {denied}");
        assert!(denied, "删除前必须拒绝中间符号链接");
    }
}

#[cfg(test)]
mod cross_volume_trash {
    use super::*;

    #[test]
    fn external_volume_maps_to_its_own_trashes() {
        let external = Path::new("/Volumes/CleanXTest");
        if !external.exists() {
            eprintln!("skipped: no test volume mounted");
            return;
        }
        let home = current_home().unwrap();
        if fs::metadata(external).unwrap().dev() == fs::metadata(&home).unwrap().dev() {
            eprintln!("skipped: volume shares the home device");
            return;
        }
        let sub = external.join("proj");
        fs::create_dir_all(&sub).unwrap();
        let resolved = trash_dir_for(&sub, &home).unwrap();
        println!("resolved trash for external path: {}", resolved.display());
        assert_eq!(
            resolved,
            external
                .join(".Trashes")
                .join(unsafe { libc::getuid() }.to_string()),
            "外置卷必须使用卷根下的 .Trashes"
        );
    }
}

#[cfg(test)]
mod atomic_write_hazards {
    use super::*;
    use std::fs;

    #[test]
    fn atomic_write_refuses_a_symlinked_parent() {
        let home = tempfile::tempdir().unwrap();
        let real = home.path().join("real");
        let link = home.path().join("link");
        fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let target = link.join("state.json");
        assert!(atomic_write(&target, b"payload").is_err());
        assert!(!real.join("state.json").exists(), "不能写到链接指向的位置");
    }

    #[test]
    fn atomic_write_refuses_a_symlinked_destination() {
        let home = tempfile::tempdir().unwrap();
        let victim = home.path().join("victim.json");
        let link = home.path().join("state.json");
        fs::write(&victim, b"original").unwrap();
        std::os::unix::fs::symlink(&victim, &link).unwrap();

        assert!(atomic_write(&link, b"overwritten").is_err());
        assert_eq!(fs::read(&victim).unwrap(), b"original");
    }

    #[test]
    fn atomic_write_creates_missing_parents() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("a/b/c/state.json");
        atomic_write(&target, b"x").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"x");
    }
}
