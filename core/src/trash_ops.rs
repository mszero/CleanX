use anyhow::{Context, Result};
use std::fs;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;

use crate::audit::AuditLog;
use crate::model::{bytes_to_mb, FailedItem, MovedItem, TrashResult};
use crate::paths::home_dir;
use crate::rules::Ruleset;
use crate::safety::ValidatedTarget;
use crate::session::ScanSession;

pub const UNDO_HINT: &str = "项目已移至 macOS 废纸篓，可手动拖回原目录。";

fn identity(target: &ValidatedTarget) -> Result<crate::safe_fs::FileIdentity> {
    crate::safe_fs::FileIdentity::of(&target.real_path)
}

#[cfg(test)]
fn revalidate(
    target: &ValidatedTarget,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
    scope: crate::safety::CleanupScope,
) -> Result<ValidatedTarget> {
    let current = crate::safety::validate_target_in(&target.item, session, home, ruleset, scope)?;
    if current.real_path != target.real_path {
        anyhow::bail!(
            "校验后目标路径发生变化，已拒绝: {}",
            target.real_path.display()
        );
    }
    Ok(current)
}

/// Manual storage-browser action. Never used by automatic cleaning or MCP.
/// The GUI supplies the original stat, not a fresh identity from a later click.
pub fn trash_storage_entry(
    path: &Path,
    expected: crate::safe_fs::FileIdentity,
) -> Result<TrashResult> {
    use crate::safe_fs::{ensure_no_symlink_components, guard, move_guarded_to_trash};
    use anyhow::{bail, ensure};
    use std::os::unix::fs::MetadataExt;
    let home = home_dir()?.canonicalize()?;
    ensure!(
        path.is_absolute() && crate::paths::normalize_lexical(path) == path,
        "路径无效"
    );
    ensure_no_symlink_components(path)?;
    ensure!(path.canonicalize()? == path, "目标路径已变化，请重新扫描");
    let on_volume = !path.starts_with(&home);
    let root = if on_volume {
        ensure!(
            crate::settings::Settings::load(&home)?.allow_removable_volumes,
            "未授权清理此卷"
        );
        let mount = Path::new("/Volumes").join(
            path.strip_prefix("/Volumes")?
                .iter()
                .next()
                .context("无效卷")?,
        );
        let volume_name = mount
            .file_name()
            .context("无效卷")?
            .to_string_lossy()
            .to_lowercase();
        ensure!(
            !volume_name.starts_with('.')
                && !matches!(
                    volume_name.as_str(),
                    "macintosh hd" | "recovery" | "vm" | "preboot" | "update"
                ),
            "不允许清理系统卷"
        );
        let device = fs::metadata(&mount)?.dev();
        ensure!(
            device != fs::metadata("/")?.dev()
                && device != fs::metadata(&home)?.dev()
                && device != fs::metadata("/Volumes")?.dev(),
            "不允许清理系统卷"
        );
        mount
    } else {
        home.clone()
    };
    let relative = path.strip_prefix(&root)?;
    ensure!(relative.components().next().is_some(), "不能移动根目录");
    let parts: Vec<_> = relative
        .iter()
        .map(|s| s.to_string_lossy().to_lowercase())
        .collect();
    // Manual storage browsing only exposes entries inside ordinary folders.
    // Reject the entire package tree, including helpers nested below Contents.
    // The two-level limit belongs to automated cleanup. This operation
    // has an explicit selection, captured identity and confirmation.
    ensure!(
        on_volume
            || parts.len() > 1
            || !matches!(
                parts[0].as_str(),
                "desktop" | "documents" | "downloads" | "movies" | "music" | "pictures" | "public"
            ),
        "不能移除标准用户目录"
    );
    if parts.iter().any(|part| {
        part.starts_with('.')
            || matches!(
                part.as_str(),
                "applications" | "application support" | "system" | "library" | "backups.backupdb"
            )
            || [
                ".app",
                ".appex",
                ".framework",
                ".bundle",
                ".xpc",
                ".kext",
                ".plugin",
            ]
            .iter()
            .any(|suffix| part.ends_with(suffix))
    }) {
        bail!("受保护目录或应用程序不能通过存储视图清理");
    }
    if on_volume {
        ensure!(
            !matches!(
                parts[0].as_str(),
                "users"
                    | "private"
                    | "usr"
                    | "bin"
                    | "sbin"
                    | "volumes"
                    | "var"
                    | "etc"
                    | "cores"
                    | "opt"
                    | "tmp"
                    | "preboot"
                    | "recovery"
                    | "vm"
                    | "update"
                    | "lost+found"
            ),
            "卷系统目录受保护"
        );
        // A developer's own dev folder on a data volume is not /dev.
        // Reject device mounts and system-owned ancestors even for a user-owned leaf.
        if parts[0] == "dev" {
            let top = root.join(relative.iter().next().context("无效卷路径")?);
            let info = fs::symlink_metadata(top)?;
            ensure!(
                info.uid() == unsafe { libc::getuid() }
                    && info.uid() != 0
                    && info.dev() == fs::metadata(&root)?.dev()
                    && !info.file_type().is_symlink(),
                "卷系统目录受保护"
            );
        }
    }
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        (meta.is_file() || meta.is_dir())
            && meta.uid() == unsafe { libc::getuid() }
            && meta.dev() == fs::metadata(&root)?.dev(),
        "不允许移动此项目"
    );
    ensure!(
        crate::safe_fs::FileIdentity::of(path)? == expected,
        "项目已改变，请重新扫描"
    );
    let target = guard(path, &home, on_volume)?;
    ensure!(
        target.real == path && target.identity == expected,
        "目标发生变化，请重新扫描"
    );
    let session = uuid::Uuid::new_v4().to_string();
    let mut audit = AuditLog::open(&home)?;
    let mut record = |phase| {
        audit.transition_with_session(
            "STORAGE",
            "MOVE_TO_TRASH",
            phase,
            &session,
            path,
            target.size_bytes,
            &session,
        )
    };
    record(crate::audit::PHASE_PREPARE)?;
    if let Err(error) = move_guarded_to_trash(&target, &home) {
        record(crate::audit::PHASE_FAILED).context("移动失败且审计失败")?;
        return Err(error);
    }
    let mut warnings = Vec::new();
    if let Err(error) = record(crate::audit::PHASE_SUCCESS) {
        warnings.push(format!("已移入废纸篓，但审计记录写入失败: {error}"));
    }
    let bytes = target.size_bytes;
    Ok(TrashResult {
        moved: vec![MovedItem {
            id: session.clone(),
            path: path.display().to_string(),
            size_bytes: bytes,
            rule_id: "storage.manual".into(),
        }],
        failed: vec![],
        reclaimed_bytes: bytes,
        reclaimed_mb: bytes_to_mb(bytes),
        trash_bytes: bytes,
        trash_mb: bytes_to_mb(bytes),
        source: "STORAGE".into(),
        session_id: session,
        undo_hint: UNDO_HINT.into(),
        audit_broken: !warnings.is_empty(),
        warnings,
    })
}

pub fn move_to_trash(session_id: &str, item_ids: &[String], source: &str) -> Result<TrashResult> {
    let home = home_dir()?;
    move_to_trash_in(&home, session_id, item_ids, source)
}

pub fn move_to_trash_in(
    home: &Path,
    session_id: &str,
    item_ids: &[String],
    source: &str,
) -> Result<TrashResult> {
    move_to_trash_scoped(home, session_id, item_ids, source, configured_scope(home))
}

fn configured_scope(home: &Path) -> crate::safety::CleanupScope {
    // The scope is read from the user's settings, never from the caller.
    match crate::settings::Settings::load(home) {
        Ok(settings) if settings.allow_removable_volumes => {
            crate::safety::CleanupScope::HomeAndRemovableVolumes
        }
        _ => crate::safety::CleanupScope::Home,
    }
}

/// Reload to honour session expiry or removal, and bind the exact reloaded
/// targets to the scope that the user previewed or approved.
pub fn move_approved_to_trash(
    home: &Path,
    session_id: &str,
    item_ids: &[String],
    source: &str,
    approved_selection: &str,
) -> Result<TrashResult> {
    let session = ScanSession::require(home, Some(session_id))?;
    anyhow::ensure!(
        session.approval_scope(item_ids)? == approved_selection,
        "清理项目已变化，请重新扫描并确认"
    );
    execute_batch(home, &session, item_ids, source, configured_scope(home))
}

pub fn move_to_trash_scoped(
    home: &Path,
    session_id: &str,
    item_ids: &[String],
    source: &str,
    scope: crate::safety::CleanupScope,
) -> Result<TrashResult> {
    let session = ScanSession::require(home, Some(session_id))?;
    execute_batch(home, &session, item_ids, source, scope)
}

fn execute_batch(
    home: &Path,
    session: &ScanSession,
    item_ids: &[String],
    source: &str,
    scope: crate::safety::CleanupScope,
) -> Result<TrashResult> {
    let session_id = &session.session_id;
    let ruleset = Ruleset::embedded().context("内置规则表损坏，已停止清理")?;
    if item_ids.is_empty() {
        anyhow::bail!("未提供任何可清理项");
    }
    let mut audit = AuditLog::open(home)?;
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let mut warnings = Vec::new();
    let mut audit_broken = false;

    let lookup = session.lookup(item_ids.len());
    for id in item_ids {
        if audit_broken {
            failed.push(FailedItem {
                id: id.clone(),
                path: String::new(),
                reason: "审计日志不可写，已停止清理".to_string(),
            });
            continue;
        }
        let Some(item) = lookup(id) else {
            failed.push(FailedItem {
                id: id.clone(),
                path: String::new(),
                reason: "该标识不在本次扫描结果中".to_string(),
            });
            continue;
        };

        let target = match crate::safety::validate_target_in(item, session, home, &ruleset, scope) {
            Ok(target) => target,
            Err(error) => {
                failed.push(FailedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    reason: error.to_string(),
                });
                continue;
            }
        };

        let before = match identity(&target) {
            Ok(current) if item.identity.as_ref() == Some(&current) => current,
            _ => {
                failed.push(FailedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    reason: "目标身份与扫描记录不符，请重新扫描并确认".to_string(),
                });
                continue;
            }
        };

        let operation = format!("trash:{}", item.path);
        let mut record_phase = |phase: &str| {
            audit.transition_with_session(
                source,
                "MOVE_TO_TRASH",
                phase,
                &operation,
                Path::new(&item.path),
                target.size_bytes,
                session_id,
            )
        };
        if let Err(error) = record_phase(crate::audit::PHASE_PREPARE) {
            audit_broken = true;
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: format!("审计日志写入失败，已熔断: {error}"),
            });
            continue;
        }

        let guarded = crate::safe_fs::GuardedTarget {
            lexical: target.real_path.clone(),
            real: target.real_path.clone(),
            identity: before,
            size_bytes: target.size_bytes,
        };
        if let Err(error) = crate::safe_fs::move_guarded_to_trash(&guarded, home) {
            audit_broken = record_phase(crate::audit::PHASE_FAILED).is_err();
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: format!("移入废纸篓失败: {error:#}"),
            });
            continue;
        }

        audit_broken = record_phase(crate::audit::PHASE_SUCCESS).is_err();
        moved.push(MovedItem {
            id: item.id.clone(),
            path: item.path.clone(),
            size_bytes: target.size_bytes,
            rule_id: item.rule_id.clone(),
        });
    }

    if audit_broken {
        warnings.push("审计日志不可写，后续项目全部跳过".to_string());
    }
    let reclaimed_bytes = moved.iter().map(|item| item.size_bytes).sum();
    Ok(TrashResult {
        moved,
        failed,
        reclaimed_bytes,
        reclaimed_mb: bytes_to_mb(reclaimed_bytes),
        trash_bytes: reclaimed_bytes,
        trash_mb: bytes_to_mb(reclaimed_bytes),
        source: source.to_string(),
        session_id: session_id.to_string(),
        undo_hint: UNDO_HINT.to_string(),
        audit_broken,
        warnings,
    })
}

pub fn is_special(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_socket() || meta.file_type().is_fifo())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;
    use crate::session::{ScanSession, SessionItem};
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn ruleset() -> Ruleset {
        Ruleset::embedded().unwrap()
    }

    fn write(path: &Path, body: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        file.write_all(body).unwrap();
    }

    fn make_project(home: &Path) -> PathBuf {
        let project = home.join("proj");
        fs::create_dir_all(&project).unwrap();
        write(&project.join("package.json"), b"{}");
        let artifact = project.join("node_modules");
        fs::create_dir_all(&artifact).unwrap();
        write(&artifact.join("dep.js"), b"x");
        artifact
    }

    fn item_for(artifact: &Path) -> SessionItem {
        SessionItem {
            id: "item-1".to_string(),
            path: artifact.display().to_string(),
            rule_id: "project-node_modules".to_string(),
            category: Category::Projects,
            size_bytes: 1,
            identity: None,
        }
    }

    fn cache_item(home: &Path) -> SessionItem {
        let cache = home.join(".npm/_cacache");
        write(&cache.join("blob"), b"cache");
        SessionItem {
            id: "cache-1".to_string(),
            path: cache.display().to_string(),
            rule_id: "node-package-caches".to_string(),
            category: Category::DevTools,
            size_bytes: 1,
            identity: None,
        }
    }

    fn store(home: &Path, mut items: Vec<SessionItem>) {
        for item in &mut items {
            item.identity = crate::safe_fs::FileIdentity::of(Path::new(&item.path)).ok();
        }
        fs::create_dir_all(home.join(".Trash")).unwrap();
        let session = ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.display().to_string()],
            items,
        };
        session.save(home).unwrap();
    }

    fn session_of(items: Vec<SessionItem>, home: &Path) -> ScanSession {
        ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.display().to_string()],
            items,
        }
    }

    fn lock_audit(home: &Path) -> PathBuf {
        let state = crate::audit::state_dir(home);
        fs::create_dir_all(&state).unwrap();
        let path = crate::audit::audit_path(home);
        write(&path, b"");
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o400);
        fs::set_permissions(&path, perms).unwrap();
        path
    }

    fn unlock(path: &Path) {
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o600);
        fs::set_permissions(path, perms).unwrap();
    }

    // --- identity -------------------------------------------------------

    #[test]
    fn identity_is_stable_without_changes() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let target = ValidatedTarget {
            item: item_for(&artifact),
            real_path: artifact.clone(),
            size_bytes: 1,
        };
        assert_eq!(identity(&target).unwrap(), identity(&target).unwrap());
    }

    #[test]
    fn identity_detects_content_change() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("blob");
        write(&file, b"one");
        let target = ValidatedTarget {
            item: item_for(&file),
            real_path: file.clone(),
            size_bytes: 3,
        };
        let before = identity(&target).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        write(&file, b"two");
        assert_ne!(before, identity(&target).unwrap());
    }

    #[test]
    fn identity_fails_for_missing_target() {
        let home = tempfile::tempdir().unwrap();
        let target = ValidatedTarget {
            item: item_for(&home.path().join("nope")),
            real_path: home.path().join("nope"),
            size_bytes: 1,
        };
        assert!(identity(&target).is_err());
    }

    // --- revalidate -----------------------------------------------------

    #[test]
    fn revalidate_accepts_unchanged_target() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = item_for(&artifact);
        let session = session_of(vec![item.clone()], home.path());
        let target =
            crate::safety::validate_target(&item, &session, home.path(), &ruleset()).unwrap();
        assert!(revalidate(
            &target,
            &session,
            home.path(),
            &ruleset(),
            crate::safety::CleanupScope::Home
        )
        .is_ok());
    }

    #[test]
    fn revalidate_rejects_symlink_swap() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = item_for(&artifact);
        let session = session_of(vec![item.clone()], home.path());
        let target =
            crate::safety::validate_target(&item, &session, home.path(), &ruleset()).unwrap();

        let elsewhere = home.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::rename(&artifact, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &artifact).unwrap();

        assert!(revalidate(
            &target,
            &session,
            home.path(),
            &ruleset(),
            crate::safety::CleanupScope::Home
        )
        .is_err());
    }

    #[test]
    fn revalidate_rejects_missing_marker() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = item_for(&artifact);
        let session = session_of(vec![item.clone()], home.path());
        let target =
            crate::safety::validate_target(&item, &session, home.path(), &ruleset()).unwrap();
        fs::remove_file(home.path().join("proj/package.json")).unwrap();
        assert!(revalidate(
            &target,
            &session,
            home.path(),
            &ruleset(),
            crate::safety::CleanupScope::Home
        )
        .is_err());
    }

    // --- argument validation --------------------------------------------

    #[test]
    fn rejects_empty_item_list() {
        let home = tempfile::tempdir().unwrap();
        store(home.path(), vec![]);
        assert!(move_to_trash_in(home.path(), "test-session", &[], "TEST").is_err());
    }

    #[test]
    fn rejects_unknown_session() {
        let home = tempfile::tempdir().unwrap();
        store(home.path(), vec![]);
        assert!(move_to_trash_in(home.path(), "other-session", &["x".into()], "TEST").is_err());
    }

    #[test]
    fn rejects_missing_session_file() {
        let home = tempfile::tempdir().unwrap();
        assert!(move_to_trash_in(home.path(), "test-session", &["x".into()], "TEST").is_err());
    }

    #[test]
    fn unknown_id_is_reported_not_fatal() {
        let home = tempfile::tempdir().unwrap();
        store(home.path(), vec![]);
        let result =
            move_to_trash_in(home.path(), "test-session", &["ghost".into()], "TEST").unwrap();
        assert!(result.moved.is_empty());
        assert_eq!(result.failed.len(), 1);
        assert!(result.failed[0].reason.contains("不在本次扫描结果"));
    }

    #[test]
    fn forged_path_is_rejected() {
        let home = tempfile::tempdir().unwrap();
        store(
            home.path(),
            vec![SessionItem {
                id: "evil".into(),
                path: "/etc/passwd".into(),
                rule_id: "node-package-caches".into(),
                category: Category::DevTools,
                size_bytes: 1,
                identity: None,
            }],
        );
        let result =
            move_to_trash_in(home.path(), "test-session", &["evil".into()], "TEST").unwrap();
        assert!(result.moved.is_empty());
        assert!(!result.failed.is_empty());
    }

    #[test]
    fn a_recreated_target_requires_a_new_scan() {
        let home = tempfile::tempdir().unwrap();
        let item = cache_item(home.path());
        store(home.path(), vec![item.clone()]);
        fs::rename(&item.path, home.path().join("previous-cache")).unwrap();
        write(&Path::new(&item.path).join("new"), b"replacement");
        let result = move_to_trash_in(home.path(), "test-session", &[item.id], "TEST").unwrap();
        assert!(result.moved.is_empty());
        assert!(Path::new(&item.path).join("new").exists());
    }

    // --- happy path -----------------------------------------------------

    #[test]
    fn moves_verified_cache_to_trash_and_audits() {
        let home = tempfile::tempdir().unwrap();
        let item = cache_item(home.path());
        store(home.path(), vec![item.clone()]);

        let result = move_to_trash_in(
            home.path(),
            "test-session",
            std::slice::from_ref(&item.id),
            "TEST",
        )
        .unwrap();

        assert_eq!(result.moved.len(), 1);
        assert!(result.failed.is_empty());
        assert!(result.reclaimed_bytes > 0);
        assert!(!result.audit_broken);
        assert!(result.warnings.is_empty());
        assert!(!Path::new(&item.path).exists(), "目标应已移走");

        let entries = crate::audit::read_audit(home.path(), 10).unwrap();
        assert_eq!(entries.len(), 2, "应先记录 PREPARE，再记录 SUCCESS");
        assert_eq!(entries[0].phase, "SUCCESS");
        assert_eq!(entries[1].phase, "PREPARE");
        assert!(entries.iter().all(|entry| entry.action == "MOVE_TO_TRASH"));
        assert!(entries.iter().all(|entry| entry.source == "TEST"));
        assert!(entries
            .iter()
            .all(|entry| entry.operation_id == entries[0].operation_id));
    }

    #[test]
    fn reported_size_matches_actual_content() {
        let home = tempfile::tempdir().unwrap();
        let item = cache_item(home.path());
        store(home.path(), vec![item.clone()]);
        let result = move_to_trash_in(
            home.path(),
            "test-session",
            std::slice::from_ref(&item.id),
            "TEST",
        )
        .unwrap();
        assert!(result.reclaimed_bytes >= 5);
        assert!((result.reclaimed_mb - result.reclaimed_bytes as f64 / 1_048_576.0).abs() < 0.0001);
    }

    #[test]
    fn mixed_ids_move_only_valid_ones() {
        let home = tempfile::tempdir().unwrap();
        let item = cache_item(home.path());
        store(home.path(), vec![item.clone()]);
        let result = move_to_trash_in(
            home.path(),
            "test-session",
            &["ghost".into(), item.id.clone()],
            "TEST",
        )
        .unwrap();
        assert_eq!(result.moved.len(), 1);
        assert_eq!(result.failed.len(), 1);
    }

    // --- fail closed ----------------------------------------------------

    #[test]
    fn unwritable_audit_stops_removal() {
        let home = tempfile::tempdir().unwrap();
        let item = cache_item(home.path());
        store(home.path(), vec![item.clone()]);
        let audit_path = lock_audit(home.path());

        let result = move_to_trash_in(
            home.path(),
            "test-session",
            std::slice::from_ref(&item.id),
            "TEST",
        );
        unlock(&audit_path);

        assert!(result.is_err(), "审计不可写时必须直接失败");
        assert!(Path::new(&item.path).exists(), "文件必须保留在原处");
    }

    #[test]
    fn second_item_is_skipped_once_audit_breaks() {
        let home = tempfile::tempdir().unwrap();
        let first = cache_item(home.path());
        let second = SessionItem {
            id: "cache-2".into(),
            path: home
                .path()
                .join("Library/Caches/Homebrew")
                .display()
                .to_string(),
            rule_id: "homebrew-cache".into(),
            category: Category::DevTools,
            size_bytes: 1,
            identity: None,
        };
        write(&home.path().join("Library/Caches/Homebrew/x.bin"), b"brew");
        store(home.path(), vec![first.clone(), second.clone()]);

        let audit_path = lock_audit(home.path());
        let result = move_to_trash_in(home.path(), "test-session", &[first.id, second.id], "TEST");
        unlock(&audit_path);
        assert!(result.is_err());
        assert!(Path::new(&first.path).exists());
        assert!(Path::new(&second.path).exists());
    }

    // --- helpers --------------------------------------------------------

    #[test]
    fn special_file_detection() {
        let home = tempfile::tempdir().unwrap();
        let plain = home.path().join("plain");
        write(&plain, b"x");
        assert!(!is_special(&plain));
        assert!(!is_special(&home.path().join("missing")));
    }

    #[test]
    fn unavailable_trash_leaves_the_source_in_place() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let target = crate::safe_fs::guard(&artifact, home.path(), false).unwrap();
        assert!(crate::safe_fs::move_guarded_to_trash(&target, home.path()).is_err());
        assert!(artifact.join("dep.js").exists());
    }

    #[test]
    fn undo_hint_mentions_trash() {
        assert!(UNDO_HINT.contains("废纸篓"));
    }
}
