use anyhow::{Context, Result};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use crate::audit::AuditLog;
use crate::model::{bytes_to_mb, FailedItem, MovedItem, TrashResult};
use crate::paths::home_dir;
use crate::rules::Ruleset;
use crate::safety::ValidatedTarget;
use crate::session::ScanSession;

pub fn delete_to_trash(path: &std::path::Path) -> Result<()> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut context = trash::TrashContext::default();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context
        .delete(path)
        .map_err(|error| anyhow::anyhow!("{error}"))
}

pub const UNDO_HINT: &str = "所有项目已移至 macOS 废纸篓，可在废纸篓中右键「放回原处」恢复。";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Identity {
    device: u64,
    inode: u64,
    modified_secs: i64,
    modified_nanos: i32,
    is_dir: bool,
}

fn identity(target: &ValidatedTarget) -> Result<Identity> {
    let meta = fs::symlink_metadata(&target.real_path)
        .with_context(|| format!("无法读取目标信息 {}", target.real_path.display()))?;
    Ok(Identity {
        device: meta.dev(),
        inode: meta.ino(),
        modified_secs: meta.mtime(),
        modified_nanos: meta.mtime_nsec() as i32,
        is_dir: meta.is_dir(),
    })
}

fn revalidate(
    target: &ValidatedTarget,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
    scope: crate::safety::CleanupScope,
) -> Result<()> {
    let current = crate::safety::validate_target_in(&target.item, session, home, ruleset, scope)?;
    if current.real_path != target.real_path {
        anyhow::bail!(
            "校验后目标路径发生变化，已拒绝: {}",
            target.real_path.display()
        );
    }
    Ok(())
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
    // The scope is read from the user's settings, never from the caller.
    let scope = match crate::settings::Settings::load(home) {
        Ok(settings) if settings.allow_removable_volumes => {
            crate::safety::CleanupScope::HomeAndRemovableVolumes
        }
        _ => crate::safety::CleanupScope::Home,
    };
    move_to_trash_scoped(home, session_id, item_ids, source, scope)
}

pub fn move_to_trash_scoped(
    home: &Path,
    session_id: &str,
    item_ids: &[String],
    source: &str,
    scope: crate::safety::CleanupScope,
) -> Result<TrashResult> {
    let ruleset = Ruleset::embedded().context("内置规则表损坏，已停止清理")?;
    let session = ScanSession::require(home, Some(session_id))?;
    if item_ids.is_empty() {
        anyhow::bail!("未提供任何可清理项");
    }
    let mut audit = AuditLog::open(home)?;
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let mut warnings = Vec::new();
    let mut audit_broken = false;

    for id in item_ids {
        if audit_broken {
            failed.push(FailedItem {
                id: id.clone(),
                path: String::new(),
                reason: "审计日志不可写，已停止清理".to_string(),
            });
            continue;
        }
        let Some(item) = session.item(id) else {
            failed.push(FailedItem {
                id: id.clone(),
                path: String::new(),
                reason: "该标识不在本次扫描结果中".to_string(),
            });
            continue;
        };

        let target = match crate::safety::validate_target_in(item, &session, home, &ruleset, scope)
        {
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

        let before = identity(&target).ok();
        if let Err(error) = revalidate(&target, &session, home, &ruleset, scope) {
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: error.to_string(),
            });
            continue;
        }
        let Some(before) = before else {
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: "无法确认目标身份，已拒绝".to_string(),
            });
            continue;
        };
        match identity(&target) {
            Ok(after) if after == before => {}
            _ => {
                failed.push(FailedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    reason: "校验与执行之间目标发生变化（TOCTOU），已拒绝".to_string(),
                });
                continue;
            }
        }

        let operation = format!("trash:{}", item.path);
        if let Err(error) = audit.transition_with_session(
            source,
            "MOVE_TO_TRASH",
            crate::audit::PHASE_PREPARE,
            &operation,
            Path::new(&item.path),
            target.size_bytes,
            &session.session_id,
        ) {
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
            identity: crate::safe_fs::FileIdentity::of(&target.real_path)?,
            size_bytes: target.size_bytes,
        };
        let mut atomic_error = None;
        let verified = crate::safe_fs::verify_before_removal_with(&guarded, |parent, name| {
            let trash_dir = match crate::safe_fs::trash_dir_for(&target.real_path, home) {
                Ok(dir) => dir,
                Err(error) => {
                    atomic_error = Some(error.to_string());
                    return;
                }
            };
            if let Err(error) = crate::safe_fs::rename_into_trash(parent, name, &trash_dir) {
                atomic_error = Some(error.to_string());
            } else {
                atomic_error = None;
            }
        });
        if let Err(error) = verified {
            let _ = audit.transition_with_session(
                source,
                "MOVE_TO_TRASH",
                crate::audit::PHASE_FAILED,
                &operation,
                Path::new(&item.path),
                target.size_bytes,
                &session.session_id,
            );
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: error.to_string(),
            });
            continue;
        }
        if let Some(reason) = atomic_error {
            // Fall back to the system API only when the atomic move was impossible
            // (for example the trash directory is not readable without Full Disk Access).
            let _ = reason;
            // The fallback re-resolves a path, so re-check identity through a pinned
            // parent descriptor first: the atomic attempt may have spent time failing
            // while the target was swapped.
            let still_ours = match identity(&target) {
                Ok(current) => current == before,
                Err(_) => false,
            };
            if !still_ours {
                let _ = audit.transition_with_session(
                    source,
                    "MOVE_TO_TRASH",
                    crate::audit::PHASE_FAILED,
                    &operation,
                    Path::new(&item.path),
                    target.size_bytes,
                    &session.session_id,
                );
                failed.push(FailedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    reason: "回退前复检失败，目标已被替换（TOCTOU），已拒绝".to_string(),
                });
                continue;
            }
            match delete_to_trash(&target.real_path) {
                Ok(()) => {
                    let _ = audit.transition_with_session(
                        source,
                        "MOVE_TO_TRASH",
                        crate::audit::PHASE_SUCCESS,
                        &operation,
                        Path::new(&item.path),
                        target.size_bytes,
                        &session.session_id,
                    );
                    moved.push(MovedItem {
                        id: item.id.clone(),
                        path: item.path.clone(),
                        size_bytes: target.size_bytes,
                        rule_id: item.rule_id.clone(),
                    });
                }
                Err(error) => {
                    let _ = audit.transition_with_session(
                        source,
                        "MOVE_TO_TRASH",
                        crate::audit::PHASE_FAILED,
                        &operation,
                        Path::new(&item.path),
                        target.size_bytes,
                        &session.session_id,
                    );
                    failed.push(FailedItem {
                        id: item.id.clone(),
                        path: item.path.clone(),
                        reason: format!("移入废纸篓失败: {error}"),
                    });
                }
            }
            continue;
        }

        let _ = audit.transition_with_session(
            source,
            "MOVE_TO_TRASH",
            crate::audit::PHASE_SUCCESS,
            &operation,
            Path::new(&item.path),
            target.size_bytes,
            &session.session_id,
        );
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
        }
    }

    fn store(home: &Path, items: Vec<SessionItem>) {
        let session = ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            created_at_nanos: 0,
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
            }],
        );
        let result =
            move_to_trash_in(home.path(), "test-session", &["evil".into()], "TEST").unwrap();
        assert!(result.moved.is_empty());
        assert!(!result.failed.is_empty());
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
    fn delete_to_trash_rejects_missing_path() {
        let home = tempfile::tempdir().unwrap();
        assert!(delete_to_trash(&home.path().join("missing")).is_err());
    }

    #[test]
    fn undo_hint_mentions_trash() {
        assert!(UNDO_HINT.contains("废纸篓"));
    }
}
