use anyhow::{anyhow, bail, Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::audit::AuditLog;
use crate::model::{bytes_to_mb, AuditEntry, DedupAction, DedupReport, FailedItem};
use crate::paths::{home_dir, is_strictly_within, normalize_lexical};
use crate::session::now_rfc3339;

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
    if roots.is_empty() {
        bail!("未提供有效的模型目录");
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
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for root in &roots {
        collect_models(root, min_bytes, &mut report, &mut by_size);
    }

    let mut audit = if dry_run {
        None
    } else {
        Some(AuditLog::open(&home)?)
    };
    run_dedup(&mut report, by_size, dry_run, source, audit.as_mut())?;
    report.finalize();
    Ok(report)
}

fn run_dedup(
    report: &mut DedupReport,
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
        report.candidate_groups += 1;
        let mut by_sample: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
        for path in paths {
            if let Ok(hash) = sample_hash(&path, size) {
                by_sample.entry(hash).or_default().push(path);
            }
        }
        for group in by_sample.values() {
            if group.len() < 2 {
                continue;
            }
            let mut by_full: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
            for path in group {
                if let Ok(hash) = full_hash(path) {
                    by_full.entry(hash).or_default().push(path.clone());
                }
            }
            for dup_paths in by_full.values() {
                if dup_paths.len() < 2 {
                    continue;
                }
                let master = &dup_paths[0];
                for target in &dup_paths[1..] {
                    match apply_clone(master, target, dry_run) {
                        Ok(()) => {
                            report.actions.push(DedupAction {
                                master_path: master.display().to_string(),
                                target_path: target.display().to_string(),
                                size_bytes: size,
                                shared_master: true,
                            });
                            if let Some(log) = audit.as_mut() {
                                let entry = AuditEntry {
                                    timestamp: now_rfc3339(),
                                    source: source.to_string(),
                                    action: "APFS_DEDUP".to_string(),
                                    target_path: target.display().to_string(),
                                    rule_id: "dedup".to_string(),
                                    reclaimed_bytes: size,
                                    session_id: String::new(),
                                };
                                let _ = log.record(&entry);
                            }
                        }
                        Err(error) => report.failed.push(FailedItem {
                            id: target.display().to_string(),
                            path: target.display().to_string(),
                            reason: error.to_string(),
                        }),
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
    run_dedup(&mut report, by_size, dry_run, "TEST", audit.as_mut())?;
    report.finalize();
    Ok(report)
}

fn snapshot(path: &Path) -> Result<(u64, u64, i64, i64)> {
    let meta = fs::metadata(path).with_context(|| format!("无法读取 {}", path.display()))?;
    Ok((meta.dev(), meta.ino(), meta.len() as i64, meta.mtime()))
}

fn apply_clone(master: &Path, target: &Path, dry_run: bool) -> Result<()> {
    if dry_run {
        return Ok(());
    }
    let before_target = snapshot(target)?;
    let before_master = snapshot(master)?;
    let parent = target.parent().context("目标缺少上级目录")?;
    let unique = format!(
        ".{}.{}.{}.apfs-clone",
        target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("model"),
        std::process::id(),
        crate::session::now_unix_nanos()
    );
    let tmp = parent.join(unique);
    apfs_clonefile(master, &tmp)?;
    if let Err(error) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }
    let after_master = snapshot(master)?;
    if after_master != before_master {
        return Err(anyhow::anyhow!(
            "基准文件在克隆过程中发生变化，已放弃: {}",
            master.display()
        ));
    }
    let after_target = snapshot(target)?;
    if after_target.2 != before_target.2 {
        return Err(anyhow::anyhow!(
            "克隆后目标大小异常（{} -> {}），已放弃",
            before_target.2,
            after_target.2
        ));
    }
    Ok(())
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
