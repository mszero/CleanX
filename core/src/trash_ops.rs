use anyhow::{Context, Result};
use std::path::Path;

use crate::audit::AuditLog;
use crate::model::{bytes_to_mb, AuditEntry, FailedItem, MovedItem, TrashResult};
use crate::paths::home_dir;
use crate::rules::Ruleset;
use crate::safety::validate_target;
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

    for id in item_ids {
        let Some(item) = session.item(id) else {
            failed.push(FailedItem {
                id: id.clone(),
                path: String::new(),
                reason: "该标识不在本次扫描结果中".to_string(),
            });
            continue;
        };
        match validate_target(item, &session, home, &ruleset) {
            Ok(target) => match delete_to_trash(&target.real_path) {
                Ok(()) => {
                    moved.push(MovedItem {
                        id: item.id.clone(),
                        path: item.path.clone(),
                        size_bytes: target.size_bytes,
                        rule_id: item.rule_id.clone(),
                    });
                    let entry = AuditEntry {
                        timestamp: now_rfc3339(),
                        source: source.to_string(),
                        action: "MOVE_TO_TRASH".to_string(),
                        target_path: item.path.clone(),
                        rule_id: item.rule_id.clone(),
                        reclaimed_bytes: target.size_bytes,
                        session_id: session.session_id.clone(),
                    };
                    let _ = audit.record(&entry);
                }
                Err(error) => failed.push(FailedItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    reason: format!("移入废纸篓失败: {error}"),
                }),
            },
            Err(error) => failed.push(FailedItem {
                id: item.id.clone(),
                path: item.path.clone(),
                reason: error.to_string(),
            }),
        }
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
    })
}
