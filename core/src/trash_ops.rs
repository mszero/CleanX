use anyhow::{Context, Result};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use crate::audit::AuditLog;
use crate::model::{bytes_to_mb, AuditEntry, FailedItem, MovedItem, TrashResult};
use crate::paths::home_dir;
use crate::rules::Ruleset;
use crate::safety::{validate_target, ValidatedTarget};
use crate::session::{now_rfc3339, ScanSession};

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
) -> Result<()> {
    let current = crate::safety::validate_target(&target.item, session, home, ruleset)?;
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

        let target = match validate_target(item, &session, home, &ruleset) {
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
        if let Err(error) = revalidate(&target, &session, home, &ruleset) {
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

        let entry = AuditEntry {
            timestamp: now_rfc3339(),
            source: source.to_string(),
            action: "MOVE_TO_TRASH".to_string(),
            target_path: item.path.clone(),
            rule_id: item.rule_id.clone(),
            reclaimed_bytes: target.size_bytes,
            session_id: session.session_id.clone(),
        };
        if let Err(error) = audit.record(&entry) {
            audit_broken = true;
            failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: format!("审计日志写入失败，已熔断: {error}"),
            });
            continue;
        }

        match delete_to_trash(&target.real_path) {
            Ok(()) => {
                moved.push(MovedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    size_bytes: target.size_bytes,
                    rule_id: item.rule_id.clone(),
                });
            }
            Err(error) => failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: format!("移入废纸篓失败: {error}"),
            }),
        }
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
    use crate::session::SessionItem;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn ruleset() -> Ruleset {
        Ruleset::embedded().unwrap()
    }

    fn project_item(artifact: &Path) -> SessionItem {
        SessionItem {
            id: "item-1".to_string(),
            path: artifact.display().to_string(),
            rule_id: "project-node_modules".to_string(),
            category: Category::Projects,
            size_bytes: 1,
        }
    }

    fn make_project(home: &Path) -> PathBuf {
        let project = home.join("proj");
        fs::create_dir_all(&project).unwrap();
        let mut marker = fs::File::create(project.join("package.json")).unwrap();
        marker.write_all(b"{}").unwrap();
        let artifact = project.join("node_modules");
        fs::create_dir_all(&artifact).unwrap();
        fs::write(artifact.join("dep.js"), b"x").unwrap();
        artifact
    }

    fn store_session(home: &Path, item: &SessionItem) {
        let session = crate::session::ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            roots: vec![home.display().to_string()],
            items: vec![item.clone()],
        };
        std::fs::create_dir_all(crate::audit::state_dir(home)).unwrap();
        crate::audit::write_json_atomic(
            &crate::audit::state_dir(home).join("session.json"),
            &session,
        )
        .unwrap();
    }

    #[test]
    fn identity_is_stable_without_changes() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let target = ValidatedTarget {
            item: project_item(&artifact),
            real_path: artifact.clone(),
            size_bytes: 1,
        };
        let before = identity(&target).unwrap();
        let after = identity(&target).unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn identity_detects_content_change() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("cache.bin");
        fs::write(&file, b"one").unwrap();
        let target = ValidatedTarget {
            item: project_item(&file),
            real_path: file.clone(),
            size_bytes: 3,
        };
        let before = identity(&target).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(&file, b"two").unwrap();
        assert_ne!(before, identity(&target).unwrap(), "内容变化必须被检测到");
    }

    #[test]
    fn revalidate_rejects_symlink_swap() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = project_item(&artifact);
        let session = crate::session::ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            roots: vec![home.path().display().to_string()],
            items: vec![item.clone()],
        };
        let rules = ruleset();
        let target = validate_target(&item, &session, home.path(), &rules).unwrap();

        let elsewhere = home.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::rename(&artifact, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &artifact).unwrap();

        assert!(
            revalidate(&target, &session, home.path(), &rules).is_err(),
            "符号链接替换后必须拒绝"
        );
    }

    #[test]
    fn revalidate_rejects_missing_marker() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = project_item(&artifact);
        let session = crate::session::ScanSession {
            session_id: "test-session".to_string(),
            created_at: crate::session::now_unix(),
            roots: vec![home.path().display().to_string()],
            items: vec![item.clone()],
        };
        let rules = ruleset();
        let target = validate_target(&item, &session, home.path(), &rules).unwrap();
        fs::remove_file(home.path().join("proj/package.json")).unwrap();
        assert!(
            revalidate(&target, &session, home.path(), &rules).is_err(),
            "项目特征消失后必须拒绝"
        );
    }

    #[test]
    fn unwritable_audit_stops_removal() {
        let home = tempfile::tempdir().unwrap();
        let artifact = make_project(home.path());
        let item = project_item(&artifact);
        store_session(home.path(), &item);

        let state = crate::audit::state_dir(home.path());
        fs::create_dir_all(&state).unwrap();
        let audit_path = crate::audit::audit_path(home.path());
        fs::write(&audit_path, b"").unwrap();
        let mut perms = fs::metadata(&audit_path).unwrap().permissions();
        perms.set_mode(0o400);
        fs::set_permissions(&audit_path, perms).unwrap();

        let result = move_to_trash_in(home.path(), "test-session", &[item.id], "TEST");

        let mut perms = fs::metadata(&audit_path).unwrap().permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&audit_path, perms).unwrap();

        assert!(result.is_err(), "审计不可写时必须直接失败");
        assert!(artifact.exists(), "文件必须保留在原处");
    }
}
