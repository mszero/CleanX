use anyhow::{anyhow, bail, Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::audit::AuditLog;
use crate::model::{
    bytes_to_mb, DedupAction, DedupRecovery, DedupRecoveryStatus, DedupReport, FailedItem,
};
use crate::paths::{home_dir, is_strictly_within, normalize_lexical};
use crate::safe_fs::{self, FileIdentity};

pub const MIN_MODEL_BYTES: u64 = 500 * 1024 * 1024;
const SAMPLE_CHUNK: u64 = 4 * 1024 * 1024;
const MODEL_EXTENSIONS: [&str; 6] = ["gguf", "safetensors", "bin", "ggml", "mlx", "ot"];

fn apfs_clonefile(src: &Path, dst: &Path) -> Result<()> {
    let src_c = CString::new(src.as_os_str().as_bytes())?;
    let dst_c = CString::new(dst.as_os_str().as_bytes())?;
    let ret = unsafe { libc::clonefile(src_c.as_ptr(), dst_c.as_ptr(), 0) };
    if ret != 0 {
        return Err(anyhow!(
            "clonefile 失败: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn sample_hash(path: &Path, size: u64) -> Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; SAMPLE_CHUNK as usize];
    let head = file.read(&mut buf)?;
    hasher.update(&buf[..head]);
    if size > SAMPLE_CHUNK * 2 {
        file.seek(SeekFrom::Start(size / 2))?;
        let mid = file.read(&mut buf)?;
        hasher.update(&buf[..mid]);
        file.seek(SeekFrom::End(-(SAMPLE_CHUNK as i64)))?;
        let tail = file.read(&mut buf)?;
        hasher.update(&buf[..tail]);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn full_hash(path: &Path) -> Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn collect_models(
    dir: &Path,
    min_bytes: u64,
    report: &mut DedupReport,
    by_size: &mut BTreeMap<u64, Vec<PathBuf>>,
) {
    let walker = jwalk::WalkDir::new(dir)
        .skip_hidden(true)
        .follow_links(false);
    for entry in walker.into_iter().flatten() {
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        if !MODEL_EXTENSIONS.contains(&ext) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() < min_bytes {
            continue;
        }
        report.scanned_files += 1;
        by_size.entry(meta.len()).or_default().push(path);
    }
}

fn valid_roots(home: &Path, dirs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let real_home = normalize_lexical(home);
    let mut roots = Vec::new();
    for dir in dirs {
        let lexical = normalize_lexical(dir);
        if !lexical.exists() || !lexical.is_dir() {
            continue;
        }
        if !is_strictly_within(&lexical, &real_home) {
            bail!("模型目录必须位于用户主目录内: {}", lexical.display());
        }
        roots.push(lexical);
    }
    Ok(roots)
}

pub fn deduplicate_models_apfs(
    dirs: &[PathBuf],
    dry_run: bool,
    source: &str,
) -> Result<DedupReport> {
    deduplicate_models_apfs_with_threshold(dirs, dry_run, source, MIN_MODEL_BYTES)
}

pub fn deduplicate_models_apfs_with_threshold(
    dirs: &[PathBuf],
    dry_run: bool,
    source: &str,
    min_bytes: u64,
) -> Result<DedupReport> {
    let home = home_dir()?;
    let roots = valid_roots(&home, dirs)?;
    let mut report = DedupReport::empty(dry_run);
    if roots.is_empty() {
        report
            .warnings
            .push("没有可扫描的模型目录，未执行任何操作".to_string());
        return Ok(report);
    }
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for root in &roots {
        collect_models(root, min_bytes, &mut report, &mut by_size);
    }

    let mut audit = if dry_run {
        None
    } else {
        Some(AuditLog::open(&home)?)
    };
    run_dedup(&mut report, &home, by_size, dry_run, source, audit.as_mut())?;
    report.finalize();
    Ok(report)
}

fn run_dedup(
    report: &mut DedupReport,
    home: &Path,
    by_size: BTreeMap<u64, Vec<PathBuf>>,
    dry_run: bool,
    source: &str,
    audit: Option<&mut AuditLog>,
) -> Result<()> {
    let mut audit = audit;
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut guarded: Vec<Guarded> = Vec::new();
        for path in paths {
            match Guarded::capture(&path, home) {
                Ok(item) if item.size == size => guarded.push(item),
                Ok(_) => report.failed.push(FailedItem {
                    id: path.display().to_string(),
                    path: path.display().to_string(),
                    reason: "文件在扫描后大小发生变化，已跳过".to_string(),
                }),
                Err(error) => report.failed.push(FailedItem {
                    id: path.display().to_string(),
                    path: path.display().to_string(),
                    reason: error.to_string(),
                }),
            }
        }
        if guarded.len() < 2 {
            continue;
        }
        report.candidate_groups += 1;

        let mut by_sample: HashMap<[u8; 32], Vec<Guarded>> = HashMap::new();
        for item in guarded {
            if let Ok(sample) = sample_hash(&item.path, item.size) {
                by_sample.entry(sample).or_default().push(item);
            }
        }
        let mut by_hash: HashMap<[u8; 32], Vec<Guarded>> = HashMap::new();
        for group in by_sample.into_values() {
            if group.len() < 2 {
                continue;
            }
            for item in group {
                match item.digest() {
                    Ok(digest) => by_hash.entry(digest).or_default().push(item),
                    Err(error) => report.failed.push(FailedItem {
                        id: item.path.display().to_string(),
                        path: item.path.display().to_string(),
                        reason: format!("{error:#}"),
                    }),
                }
            }
        }

        for group in by_hash.values() {
            if group.len() < 2 {
                continue;
            }
            let master = &group[0];
            for target in &group[1..] {
                let operation = format!("dedup:{}", target.path.display());
                if let Some(log) = audit.as_mut() {
                    if let Err(error) = log.transition(
                        source,
                        "APFS_DEDUP",
                        "PREPARE",
                        &operation,
                        &target.path,
                        size,
                    ) {
                        report.failed.push(FailedItem {
                            id: target.path.display().to_string(),
                            path: target.path.display().to_string(),
                            reason: format!("审计写入失败，已停止: {error}"),
                        });
                        report
                            .warnings
                            .push("审计日志不可写，去重已中止".to_string());
                        return Ok(());
                    }
                }

                let mut recovery = None;
                let result = apply_clone(master, target, dry_run, &mut recovery);
                let phase = match result {
                    Ok(()) => {
                        report.actions.push(DedupAction {
                            master_path: master.path.display().to_string(),
                            target_path: target.path.display().to_string(),
                            size_bytes: size,
                            shared_master: true,
                            backup_path: recovery
                                .as_ref()
                                .map(|entry: &DedupRecovery| entry.backup_path.clone()),
                        });
                        "SUCCESS"
                    }
                    Err(error) => {
                        report.failed.push(FailedItem {
                            id: target.path.display().to_string(),
                            path: target.path.display().to_string(),
                            reason: format!("{error:#}"),
                        });
                        "FAILED"
                    }
                };
                report.recovery.extend(recovery);
                if let Some(log) = audit.as_mut() {
                    if let Err(error) =
                        log.transition(source, "APFS_DEDUP", phase, &operation, &target.path, size)
                    {
                        report.warnings.push(format!(
                            "去重审计写入失败（{phase}），后续操作已停止。{}: {error:#}",
                            target.path.display()
                        ));
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
fn dedup_within_home(
    home: &Path,
    dirs: &[PathBuf],
    dry_run: bool,
    min_bytes: u64,
) -> Result<DedupReport> {
    let roots = valid_roots(home, dirs)?;
    let mut report = DedupReport::empty(dry_run);
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for root in &roots {
        collect_models(root, min_bytes, &mut report, &mut by_size);
    }
    let mut audit = if dry_run {
        None
    } else {
        Some(AuditLog::open(home)?)
    };
    run_dedup(&mut report, home, by_size, dry_run, "TEST", audit.as_mut())?;
    report.finalize();
    Ok(report)
}

fn file_hash(path: &Path) -> Result<[u8; 32]> {
    full_hash(path)
}

struct Guarded {
    path: PathBuf,
    identity: FileIdentity,
    /// Full-content digest, computed lazily: only files that survive the size and
    /// sample-hash filters need it. Large model files are expensive to hash twice.
    hash: OnceLock<[u8; 32]>,
    size: u64,
}

impl Guarded {
    fn capture(path: &Path, home: &Path) -> Result<Self> {
        let target = safe_fs::guard(path, home, false)?;
        if target.identity.is_directory() {
            bail!("模型去重只支持普通文件: {}", path.display());
        }
        Ok(Guarded {
            path: target.real,
            identity: target.identity,
            hash: OnceLock::new(),
            size: target.size_bytes,
        })
    }

    fn unchanged(&self) -> Result<()> {
        let current = FileIdentity::of(&self.path)?;
        if current != self.identity {
            bail!("文件在校验后被修改: {}", self.path.display());
        }
        Ok(())
    }

    fn digest(&self) -> Result<[u8; 32]> {
        if let Some(hash) = self.hash.get() {
            return Ok(*hash);
        }
        let hash = file_hash(&self.path)?;
        let _ = self.hash.set(hash);
        Ok(hash)
    }

    fn verify_content(&self) -> Result<()> {
        let expected = *self
            .hash
            .get()
            .context("内部错误：在计算摘要前进行了内容校验")?;
        let hash = file_hash(&self.path)?;
        if hash != expected {
            bail!("文件内容在操作过程中发生变化: {}", self.path.display());
        }
        Ok(())
    }
}

fn stage_clone(master: &Guarded, target: &Guarded) -> Result<PathBuf> {
    let temp = safe_fs::unique_sibling(&target.path, "apfs-clone")?;
    apfs_clonefile(&master.path, &temp)?;

    let verified = (|| -> Result<()> {
        let staged = FileIdentity::of(&temp)?;
        anyhow::ensure!(staged.size == master.size, "克隆文件大小与基准不一致");
        anyhow::ensure!(
            file_hash(&temp)? == master.digest()?,
            "克隆文件内容与基准不一致"
        );
        Ok(())
    })();
    if let Err(error) = verified {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(temp)
}

/// Only replace a file whose security metadata the staged clone can preserve.
fn check_replacement_metadata(original: &Path, replacement: &Path) -> Result<()> {
    use std::os::macos::fs::MetadataExt;

    fn basic_metadata(path: &Path) -> Result<(u32, u32, u32, u32)> {
        let meta = fs::symlink_metadata(path)?;
        anyhow::ensure!(
            meta.is_file() && meta.st_nlink() == 1,
            "只支持独立的普通模型文件"
        );
        Ok((
            meta.st_mode(),
            meta.st_uid(),
            meta.st_gid(),
            meta.st_flags(),
        ))
    }

    anyhow::ensure!(
        basic_metadata(original)? == basic_metadata(replacement)?,
        "克隆会改变目标的权限、所有者、组或文件标志，已跳过去重"
    );
    fn checked_attributes(path: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        let flags = libc::COPYFILE_CHECK | libc::COPYFILE_ACL | libc::COPYFILE_NOFOLLOW_SRC;
        let acl =
            unsafe { libc::copyfile(path.as_ptr(), std::ptr::null(), std::ptr::null_mut(), flags) };
        if acl < 0 {
            return Err(std::io::Error::last_os_error()).context("无法检查模型 ACL");
        }
        anyhow::ensure!(
            acl as u32 & libc::COPYFILE_ACL == 0,
            "模型包含 ACL，已跳过去重"
        );

        // macOS may attach provenance even to locally created files. Compare all
        // attribute values, and skip when a large or unstable attribute cannot be verified.
        let names = read_attribute_bytes(|buffer, size| unsafe {
            libc::listxattr(path.as_ptr(), buffer.cast(), size, libc::XATTR_NOFOLLOW)
        })?;
        names
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
            .map(|name| {
                let key = CString::new(name)?;
                let value = read_attribute_bytes(|buffer, size| unsafe {
                    libc::getxattr(
                        path.as_ptr(),
                        key.as_ptr(),
                        buffer,
                        size,
                        0,
                        libc::XATTR_NOFOLLOW,
                    )
                })?;
                Ok((name.to_vec(), value))
            })
            .collect()
    }

    fn read_attribute_bytes(read: impl Fn(*mut libc::c_void, usize) -> isize) -> Result<Vec<u8>> {
        let expected = read(std::ptr::null_mut(), 0);
        if expected < 0 {
            return Err(std::io::Error::last_os_error()).context("无法读取模型扩展属性");
        }
        anyhow::ensure!(expected <= 1_048_576, "模型扩展属性过大，无法安全复核");
        let mut bytes = vec![0; expected as usize];
        let count = read(bytes.as_mut_ptr().cast(), bytes.len());
        anyhow::ensure!(
            count == expected,
            "模型扩展属性在检查期间发生变化或无法读取"
        );
        Ok(bytes)
    }

    anyhow::ensure!(
        checked_attributes(original)? == checked_attributes(replacement)?,
        "克隆会改变目标的扩展属性，已跳过去重"
    );
    Ok(())
}

fn commit_swap(
    master: &Guarded,
    target: &Guarded,
    staged: &Path,
    recovery: &mut Option<DedupRecovery>,
) -> Result<()> {
    let staged_identity = FileIdentity::of(staged)?;
    master.verify_content()?;
    master.unchanged()?;
    check_replacement_metadata(&target.path, staged)?;
    target.unchanged()?;

    let backup = safe_fs::unique_sibling(&target.path, "backup")?;
    safe_fs::rename_exclusive(&target.path, &backup)
        .with_context(|| format!("无法备份目标 {}", target.path.display()))?;

    let install = (|| -> Result<()> {
        anyhow::ensure!(
            FileIdentity::of(&backup)? == target.identity,
            "备份身份与原文件不一致"
        );
        check_replacement_metadata(&backup, staged)?;
        safe_fs::rename_exclusive(staged, &target.path)?;
        anyhow::ensure!(
            FileIdentity::of(&target.path)? == staged_identity
                && file_hash(&target.path)? == master.digest()?
                && FileIdentity::of(&target.path)? == staged_identity,
            "替换后无法确认模型的身份或内容"
        );
        Ok(())
    })();
    let (status, detail) = if install.is_err() {
        match rollback(&backup, &target.path) {
            Ok(()) => (DedupRecoveryStatus::Restored, None),
            Err(error) => (
                DedupRecoveryStatus::ManualRestore,
                Some(format!("{error:#}")),
            ),
        }
    } else {
        let remove = (|| -> Result<()> {
            anyhow::ensure!(
                FileIdentity::of(&backup)? == target.identity,
                "备份身份已变化"
            );
            check_replacement_metadata(&backup, &target.path)?;
            fs::remove_file(&backup)?;
            Ok(())
        })();
        match remove {
            Ok(()) => return Ok(()),
            Err(error) => (
                DedupRecoveryStatus::BackupRetained,
                Some(format!("{error:#}")),
            ),
        }
    };
    *recovery = Some(DedupRecovery {
        target_path: target.path.display().to_string(),
        backup_path: backup.display().to_string(),
        status,
        detail,
    });
    install
}

fn rollback(backup: &Path, target: &Path) -> Result<()> {
    safe_fs::rename_exclusive(backup, target)
}

fn apply_clone(
    master: &Guarded,
    target: &Guarded,
    dry_run: bool,
    recovery: &mut Option<DedupRecovery>,
) -> Result<()> {
    if dry_run {
        return check_replacement_metadata(&target.path, &master.path);
    }
    let staged = stage_clone(master, target)?;
    let result = commit_swap(master, target, &staged, recovery);
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

pub fn dedup_summary(report: &DedupReport) -> String {
    format!(
        "{} 个重复模型可释放 {:.2} MB",
        report.duplicate_files,
        bytes_to_mb(report.reclaimed_bytes)
    )
}

#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    fn clones_duplicate_models() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let payload = vec![7u8; 2 * 1024 * 1024];
        std::fs::write(a.join("dup.gguf"), &payload).unwrap();
        std::fs::write(b.join("dup.gguf"), &payload).unwrap();
        let dirs = vec![a.clone(), b.clone()];
        let report = dedup_within_home(home.path(), &dirs, false, 1024).unwrap();
        assert_eq!(report.actions.len(), 1);
        assert_eq!(report.reclaimed_bytes, 2 * 1024 * 1024);
        assert_eq!(
            std::fs::read(a.join("dup.gguf")).unwrap().len(),
            2 * 1024 * 1024
        );
        assert_eq!(
            std::fs::read(b.join("dup.gguf")).unwrap().len(),
            2 * 1024 * 1024
        );
    }
}

#[cfg(test)]
mod hardening {
    use super::*;
    use crate::safe_fs::FileIdentity;

    fn model(dir: &Path, name: &str, payload: &[u8]) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, payload).unwrap();
        path
    }

    #[test]
    fn refuses_when_target_changes_before_commit() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        let payload = vec![3u8; 4096];
        let master_path = model(&a, "m.gguf", &payload);
        let target_path = model(&b, "m.gguf", &payload);

        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();

        // Rewrite the target after it was captured, before the swap happens.
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(&target_path, vec![9u8; 4096]).unwrap();

        let staged = stage_clone(&master, &target).unwrap();
        let result = commit_swap(&master, &target, &staged, &mut None);
        let _ = fs::remove_file(&staged);

        assert!(result.is_err(), "目标变化后必须放弃替换");
        assert_eq!(
            fs::read(&target_path).unwrap(),
            vec![9u8; 4096],
            "原文件必须保留"
        );
    }

    #[test]
    fn refuses_when_master_changes_before_commit() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        let payload = vec![4u8; 4096];
        let master_path = model(&a, "m.gguf", &payload);
        let target_path = model(&b, "m.gguf", &payload);

        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();
        let original = fs::read(&target_path).unwrap();

        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(&master_path, vec![8u8; 4096]).unwrap();

        // The master changed, so either staging or the commit check must refuse.
        let outcome = match stage_clone(&master, &target) {
            Ok(staged) => {
                let result = commit_swap(&master, &target, &staged, &mut None);
                let _ = fs::remove_file(&staged);
                result
            }
            Err(error) => Err(error),
        };

        assert!(outcome.is_err(), "基准变化后必须放弃替换");
        assert_eq!(fs::read(&target_path).unwrap(), original);
    }

    #[test]
    fn failed_post_install_verification_reports_the_preserved_original() {
        let home = tempfile::tempdir().unwrap();
        let master_path = model(&home.path().join("a"), "x.gguf", b"original");
        let target_path = model(&home.path().join("b"), "x.gguf", b"original");
        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();
        master.digest().unwrap();
        let staged = model(&home.path().join("b"), "staged.gguf", b"modified");
        let mut recovery = None;
        assert!(commit_swap(&master, &target, &staged, &mut recovery).is_err());
        let entry = recovery.unwrap();
        assert!(matches!(entry.status, DedupRecoveryStatus::ManualRestore));
        assert_eq!(fs::read(entry.backup_path).unwrap(), b"original");
        assert_eq!(fs::read(target_path).unwrap(), b"modified");
    }

    #[test]
    fn replacement_with_different_permissions_leaves_original_in_place() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir().unwrap();
        let master_path = model(&home.path().join("a"), "x.gguf", b"original");
        let target_path = model(&home.path().join("b"), "x.gguf", b"original");
        fs::set_permissions(&master_path, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&target_path, fs::Permissions::from_mode(0o600)).unwrap();
        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();
        assert!(apply_clone(&master, &target, false, &mut None).is_err());
        assert_eq!(FileIdentity::of(&target_path).unwrap(), target.identity);
    }

    #[test]
    fn replacement_must_preserve_target_extended_attributes() {
        let home = tempfile::tempdir().unwrap();
        let original = model(home.path(), "original.gguf", b"content");
        let replacement = model(home.path(), "replacement.gguf", b"content");
        assert!(check_replacement_metadata(&original, &replacement).is_ok());
        let path = CString::new(original.as_os_str().as_bytes()).unwrap();
        let key = c"com.cleanx.test";
        let value = b"original metadata";
        assert_eq!(
            unsafe {
                libc::setxattr(
                    path.as_ptr(),
                    key.as_ptr(),
                    value.as_ptr().cast(),
                    value.len(),
                    0,
                    0,
                )
            },
            0
        );
        assert!(check_replacement_metadata(&original, &replacement).is_err());
    }

    #[test]
    fn successful_swap_frees_space_and_keeps_content() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        let payload = vec![5u8; 8192];
        let master_path = model(&a, "m.gguf", &payload);
        let target_path = model(&b, "m.gguf", &payload);

        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();
        apply_clone(&master, &target, false, &mut None).unwrap();

        assert_eq!(fs::read(&target_path).unwrap(), payload, "目标内容保持完整");
        let leftover_backups: Vec<_> = fs::read_dir(&b)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains("backup"))
            .collect();
        assert!(leftover_backups.is_empty(), "成功后不应残留备份副本");

        let target_id = FileIdentity::of(&target_path).unwrap();
        let master_id = FileIdentity::of(&master_path).unwrap();
        assert_eq!(target_id.size, master_id.size);
    }

    #[test]
    fn staged_clone_verifies_content() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        let payload = vec![6u8; 4096];
        let master_path = model(&a, "m.gguf", &payload);
        let target_path = model(&b, "m.gguf", &payload);
        let master = Guarded::capture(&master_path, home.path()).unwrap();
        let target = Guarded::capture(&target_path, home.path()).unwrap();

        let staged = stage_clone(&master, &target).unwrap();
        let staged_bytes = fs::read(&staged).unwrap();
        fs::remove_file(&staged).unwrap();
        assert_eq!(staged_bytes, payload);
    }

    #[test]
    fn concurrent_dedup_runs_do_not_crash_or_corrupt() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("a");
        let b = home.path().join("b");
        let payload = vec![7u8; 16384];
        model(&a, "m.gguf", &payload);
        model(&b, "m.gguf", &payload);

        let home_path = home.path().to_path_buf();
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let home_path = home_path.clone();
                let a = a.clone();
                let b = b.clone();
                std::thread::spawn(move || {
                    let dirs = vec![a, b];
                    dedup_within_home(&home_path, &dirs, false, 1024)
                })
            })
            .collect();

        let mut completed = 0;
        for handle in handles {
            if handle.join().unwrap().is_ok() {
                completed += 1;
            }
        }
        assert!(completed >= 1, "至少一次去重应完成");
        assert_eq!(fs::read(a.join("m.gguf")).unwrap(), payload);
        assert_eq!(fs::read(b.join("m.gguf")).unwrap(), payload);
    }
}

#[cfg(test)]
mod rollback_safety {
    use super::*;
    use std::fs;

    #[test]
    fn rollback_refuses_to_overwrite_an_occupant() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("model.gguf");
        let backup = dir.path().join("model.gguf.backup");

        fs::write(&target, b"someone-elses-work").unwrap();
        fs::write(&backup, b"original").unwrap();

        assert!(rollback(&backup, &target).is_err());

        assert_eq!(
            fs::read(&target).unwrap(),
            b"someone-elses-work",
            "第三方写入的内容必须保持不变"
        );
        assert_eq!(
            fs::read(&backup).unwrap(),
            b"original",
            "备份必须保留以便人工恢复"
        );
    }

    #[test]
    fn rollback_restores_when_the_target_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("model.gguf");
        let backup = dir.path().join("model.gguf.backup");
        fs::write(&backup, b"original").unwrap();

        rollback(&backup, &target).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert!(!backup.exists(), "恢复后备份应被移走");
    }

    #[test]
    fn rename_exclusive_rejects_an_existing_destination() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::write(&a, b"new").unwrap();
        fs::write(&b, b"existing").unwrap();

        assert!(safe_fs::rename_exclusive(&a, &b).is_err());
        assert_eq!(fs::read(&b).unwrap(), b"existing", "目标内容不能被改动");
        assert_eq!(fs::read(&a).unwrap(), b"new");
    }

    #[test]
    fn rename_exclusive_moves_when_destination_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::write(&a, b"payload").unwrap();

        safe_fs::rename_exclusive(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"payload");
        assert!(!a.exists());
    }
}
