use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::audit::state_dir;
use crate::session::now_unix;

pub const TOKEN_TTL_SECONDS: i64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Trash,
    Uninstall,
    Dedup,
    Startup,
    AutoClean,
    Settings,
}

impl Operation {
    pub fn parse(raw: &str) -> Option<Operation> {
        match raw {
            "trash" => Some(Operation::Trash),
            "uninstall" => Some(Operation::Uninstall),
            "dedup" => Some(Operation::Dedup),
            "startup" => Some(Operation::Startup),
            "auto_clean" => Some(Operation::AutoClean),
            "settings" => Some(Operation::Settings),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Operation::Trash => "trash",
            Operation::Uninstall => "uninstall",
            Operation::Dedup => "dedup",
            Operation::Startup => "startup",
            Operation::AutoClean => "auto_clean",
            Operation::Settings => "settings",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub token: String,
    pub operation: Operation,
    pub targets: Vec<String>,
    pub issued_at: i64,
    pub expires_at: i64,
    pub source: String,
}

fn approval_dir(home: &Path) -> PathBuf {
    state_dir(home).join("approvals")
}

fn token_path(home: &Path, token: &str) -> PathBuf {
    approval_dir(home).join(format!("{token}.json"))
}

pub fn issue(
    home: &Path,
    operation: Operation,
    targets: &[String],
    source: &str,
) -> Result<ApprovalRequest> {
    let dir = approval_dir(home);
    fs::create_dir_all(&dir).with_context(|| format!("无法创建批准目录 {}", dir.display()))?;

    let token = random_token();
    let now = now_unix();
    let request = ApprovalRequest {
        token: token.clone(),
        operation,
        targets: targets.to_vec(),
        issued_at: now,
        expires_at: now + TOKEN_TTL_SECONDS,
        source: source.to_string(),
    };

    let payload = serde_json::to_vec_pretty(&request)?;
    crate::safe_fs::create_private_file(&token_path(home, &token), &payload)?;
    Ok(request)
}

pub fn consume(
    home: &Path,
    token: &str,
    operation: Operation,
    targets: &[String],
) -> Result<ApprovalRequest> {
    let path = token_path(home, token);
    if !path.exists() {
        bail!("批准令牌不存在或已被使用");
    }
    let raw = fs::read(&path).with_context(|| format!("无法读取批准令牌 {}", path.display()))?;
    let request: ApprovalRequest =
        serde_json::from_slice(&raw).with_context(|| format!("批准令牌损坏 {}", path.display()))?;

    let result = verify(&request, operation, targets);
    fs::remove_file(&path).ok();
    result.map(|_| request)
}

fn verify(request: &ApprovalRequest, operation: Operation, targets: &[String]) -> Result<()> {
    if now_unix() > request.expires_at {
        bail!("批准令牌已过期，请重新批准");
    }
    if request.operation != operation {
        bail!(
            "批准令牌的操作类型不匹配（令牌为 {}，当前为 {}）",
            request.operation.as_str(),
            operation.as_str()
        );
    }
    let missing: Vec<&String> = targets
        .iter()
        .filter(|target| !request.targets.contains(target))
        .collect();
    if !missing.is_empty() {
        bail!("批准令牌不覆盖以下目标: {missing:?}");
    }
    Ok(())
}

pub fn pending(home: &Path) -> Result<Vec<ApprovalRequest>> {
    let dir = approval_dir(home);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read(&path) else { continue };
        let Ok(request) = serde_json::from_slice::<ApprovalRequest>(&raw) else {
            continue;
        };
        if now_unix() <= request.expires_at {
            items.push(request);
        } else {
            fs::remove_file(&path).ok();
        }
    }
    items.sort_by_key(|item| item.issued_at);
    Ok(items)
}

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    if fs::File::open("/dev/urandom")
        .and_then(|mut source| std::io::Read::read_exact(&mut source, &mut bytes))
        .is_err()
    {
        let nanos = crate::session::now_unix_nanos();
        bytes[..16].copy_from_slice(&nanos.to_le_bytes());
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn token_round_trip() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/a".to_string()];
        let request = issue(home.path(), Operation::Trash, &targets, "TEST").unwrap();
        let consumed = consume(home.path(), &request.token, Operation::Trash, &targets).unwrap();
        assert_eq!(consumed.operation, Operation::Trash);
    }

    #[test]
    fn token_is_single_use() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/a".to_string()];
        let request = issue(home.path(), Operation::Uninstall, &targets, "TEST").unwrap();
        consume(home.path(), &request.token, Operation::Uninstall, &targets).unwrap();
        assert!(consume(home.path(), &request.token, Operation::Uninstall, &targets).is_err());
    }

    #[test]
    fn rejects_operation_mismatch() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/a".to_string()];
        let request = issue(home.path(), Operation::Trash, &targets, "TEST").unwrap();
        assert!(consume(home.path(), &request.token, Operation::Uninstall, &targets).is_err());
    }

    #[test]
    fn rejects_extra_targets() {
        let home = tempfile::tempdir().unwrap();
        let request = issue(
            home.path(),
            Operation::Trash,
            &["/tmp/a".to_string()],
            "TEST",
        )
        .unwrap();
        let targets = vec!["/tmp/a".to_string(), "/tmp/b".to_string()];
        assert!(consume(home.path(), &request.token, Operation::Trash, &targets).is_err());
    }

    #[test]
    fn rejects_unknown_token() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/a".to_string()];
        assert!(consume(home.path(), "deadbeef", Operation::Trash, &targets).is_err());
    }

    #[test]
    fn rejects_expired_token() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/a".to_string()];
        let mut request = issue(home.path(), Operation::Trash, &targets, "TEST").unwrap();
        request.expires_at = now_unix() - 1;
        let path = token_path(home.path(), &request.token);
        fs::write(&path, serde_json::to_vec(&request).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(consume(home.path(), &request.token, Operation::Trash, &targets).is_err());
    }

    #[test]
    fn pending_lists_active_tokens() {
        let home = tempfile::tempdir().unwrap();
        issue(home.path(), Operation::Dedup, &["/tmp/x".into()], "TEST").unwrap();
        let items = pending(home.path()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].operation, Operation::Dedup);
    }
}
