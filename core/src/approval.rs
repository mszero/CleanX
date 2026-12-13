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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    pub operation: Operation,
    pub targets: Vec<String>,
    pub issued_at: i64,
    pub expires_at: i64,
    pub source: String,
    /// Optional digest of the execution parameters the user approved, so a token
    /// cannot be reused with wider scope (for example a smaller size threshold).
    #[serde(default)]
    pub scope: Option<String>,
}

fn approval_dir(home: &Path) -> PathBuf {
    state_dir(home).join("approvals")
}

fn token_path(home: &Path, token: &str) -> PathBuf {
    approval_dir(home).join(format!("v2-{}.json", blake3::hash(token.as_bytes())))
}

pub fn issue_with_scope(
    home: &Path,
    operation: Operation,
    targets: &[String],
    source: &str,
    scope: Option<&str>,
) -> Result<ApprovalRequest> {
    issue_using_entropy(home, operation, targets, source, scope, getrandom::fill)
}

fn issue_using_entropy(
    home: &Path,
    operation: Operation,
    targets: &[String],
    source: &str,
    scope: Option<&str>,
    fill: impl FnOnce(&mut [u8]) -> std::result::Result<(), getrandom::Error>,
) -> Result<ApprovalRequest> {
    let scope = scope
        .filter(|value| !value.trim().is_empty())
        .context("批准必须指定操作参数 --scope-detail")?;
    let token = random_token(fill)?;
    let dir = approval_dir(home);
    fs::create_dir_all(&dir).with_context(|| format!("无法创建批准目录 {}", dir.display()))?;
    crate::safe_fs::ensure_no_symlink_components(&dir)?;

    let now = now_unix();
    let request = ApprovalRequest {
        token: token.clone(),
        operation,
        targets: targets.to_vec(),
        issued_at: now,
        expires_at: now + TOKEN_TTL_SECONDS,
        source: source.to_string(),
        scope: Some(scope.to_string()),
    };

    let mut stored = request.clone();
    stored.token.clear();
    let payload = serde_json::to_vec_pretty(&stored)?;
    crate::safe_fs::create_private_file(&token_path(home, &token), &payload)?;
    Ok(request)
}

/// Atomically claims a token.
///
/// The token file is renamed to a claim path with `RENAME_EXCL`, which is a single
/// atomic operation: only one process can win the rename, and every other attempt
/// fails with `EEXIST`. The claim is removed afterwards so a failed verification
/// does not leave tokens behind, and the caller never proceeds on a token another
/// process has already claimed.
pub fn consume_with_scope(
    home: &Path,
    token: &str,
    operation: Operation,
    targets: &[String],
    scope: Option<&str>,
) -> Result<ApprovalRequest> {
    if !is_valid_token(token) {
        bail!("批准令牌格式非法");
    }
    let path = token_path(home, token);
    if !path.exists() {
        bail!("批准令牌不存在或已被使用");
    }

    let claim = claim_path(home, token);
    claim_token(&path, &claim)?;

    let outcome = (|| -> Result<ApprovalRequest> {
        let raw =
            fs::read(&claim).with_context(|| format!("无法读取批准令牌 {}", claim.display()))?;
        let request: ApprovalRequest = serde_json::from_slice(&raw)
            .with_context(|| format!("批准令牌损坏 {}", claim.display()))?;
        anyhow::ensure!(request.token.is_empty(), "旧版令牌已失效，请重新批准");
        verify(&request, operation, targets, scope)?;
        Ok(request)
    })();

    let _ = fs::remove_file(&claim);
    outcome
}

fn is_valid_token(token: &str) -> bool {
    token.len() == 48 && token.chars().all(|c| c.is_ascii_hexdigit())
}

fn claim_path(home: &Path, token: &str) -> PathBuf {
    token_path(home, token).with_extension("claimed")
}

fn claim_token(source: &Path, claim: &Path) -> Result<()> {
    use std::ffi::CString;

    let parent = source.parent().context("批准目录缺失")?;
    crate::safe_fs::ensure_no_symlink_components(parent)?;
    let dir = crate::safe_fs::ParentDir::open_path(parent)?;
    anyhow::ensure!(
        fs::symlink_metadata(source)?.is_file(),
        "批准记录必须是普通文件"
    );
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .context("批准令牌缺少文件名")?;
    let target = claim
        .file_name()
        .and_then(|name| name.to_str())
        .context("批准声明缺少文件名")?;

    let c_from = CString::new(name)?;
    let c_to = CString::new(target.as_bytes())?;
    let rc = unsafe {
        libc::renameatx_np(
            dir.raw(),
            c_from.as_ptr(),
            dir.raw(),
            c_to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EEXIST) => bail!("批准令牌已被其他进程使用"),
        Some(libc::ENOENT) => bail!("批准令牌不存在或已被使用"),
        _ => bail!("无法认领批准令牌: {error}"),
    }
}

fn verify(
    request: &ApprovalRequest,
    operation: Operation,
    targets: &[String],
    scope: Option<&str>,
) -> Result<()> {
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
    if scope.is_none() || request.scope.as_deref() != scope {
        bail!("批准令牌的操作参数与当前请求不一致，请重新批准");
    }
    Ok(())
}

pub fn pending(home: &Path) -> Result<Vec<ApprovalRequest>> {
    let dir = approval_dir(home);
    crate::safe_fs::ensure_no_symlink_components(&dir)?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let is_current = path
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("v2-"));
        if !is_current {
            // Old names contained the secret and are no longer accepted.
            if path
                .file_stem()
                .and_then(|name| name.to_str())
                .is_some_and(is_valid_token)
            {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        let Ok(raw) = fs::read(&path) else { continue };
        let Ok(request) = serde_json::from_slice::<ApprovalRequest>(&raw) else {
            continue;
        };
        if request.token.is_empty() && request.scope.is_some() && now_unix() <= request.expires_at {
            items.push(request);
        } else {
            fs::remove_file(&path).ok();
        }
    }
    items.sort_by_key(|item| item.issued_at);
    Ok(items)
}

fn random_token(
    fill: impl FnOnce(&mut [u8]) -> std::result::Result<(), getrandom::Error>,
) -> Result<String> {
    let mut bytes = [0u8; 24];
    fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("无法获取授权令牌所需的安全随机数: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
fn issue(
    home: &Path,
    operation: Operation,
    targets: &[String],
    source: &str,
) -> Result<ApprovalRequest> {
    issue_with_scope(home, operation, targets, source, Some("test-scope"))
}

#[cfg(test)]
fn consume(
    home: &Path,
    token: &str,
    operation: Operation,
    targets: &[String],
) -> Result<ApprovalRequest> {
    consume_with_scope(home, token, operation, targets, Some("test-scope"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn entropy_failure_refuses_to_issue_a_token() {
        let home = tempfile::tempdir().unwrap();
        let result = issue_using_entropy(
            home.path(),
            Operation::Trash,
            &[],
            "TEST",
            Some("test-scope"),
            |bytes| {
                bytes[0] = 42;
                Err(getrandom::Error::UNSUPPORTED)
            },
        );
        assert!(result.is_err());
        assert!(!approval_dir(home.path()).exists());
    }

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
        let token = std::mem::take(&mut request.token);
        let path = token_path(home.path(), &token);
        fs::write(&path, serde_json::to_vec(&request).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(consume(home.path(), &token, Operation::Trash, &targets).is_err());
    }

    #[test]
    fn scoped_approval_requires_a_scope_and_keeps_the_secret_off_disk() {
        let home = tempfile::tempdir().unwrap();
        let targets = ["settings".to_string()];
        assert!(
            issue_with_scope(home.path(), Operation::Settings, &targets, "TEST", None).is_err()
        );
        let request = issue(home.path(), Operation::Settings, &targets, "TEST").unwrap();
        let path = token_path(home.path(), &request.token);
        assert!(!path.to_string_lossy().contains(&request.token));
        assert!(!fs::read_to_string(path).unwrap().contains(&request.token));
        assert!(pending(home.path()).unwrap()[0].token.is_empty());
        assert!(consume_with_scope(
            home.path(),
            &request.token,
            Operation::Settings,
            &targets,
            Some("other")
        )
        .is_err());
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

#[cfg(test)]
mod race_tests {
    use super::*;

    #[test]
    fn concurrent_consume_has_exactly_one_winner() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/x".to_string()];
        let request = issue(home.path(), Operation::Trash, &targets, "TEST").unwrap();

        let dir = home.path().to_path_buf();
        let token = request.token.clone();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.clone();
                let token = token.clone();
                let targets = targets.clone();
                std::thread::spawn(move || {
                    consume(&dir, &token, Operation::Trash, &targets).is_ok()
                })
            })
            .collect();

        let wins = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .filter(|won| *won)
            .count();
        assert_eq!(wins, 1, "同一个批准只能被消费一次");
    }

    #[test]
    fn rejects_malformed_token() {
        let home = tempfile::tempdir().unwrap();
        let targets = vec!["/tmp/x".to_string()];
        assert!(consume(home.path(), "../../etc/passwd", Operation::Trash, &targets).is_err());
        assert!(consume(home.path(), "short", Operation::Trash, &targets).is_err());
        assert!(consume(home.path(), &"z".repeat(48), Operation::Trash, &targets).is_err());
    }

    #[test]
    fn failure_does_not_leave_a_claim() {
        let home = tempfile::tempdir().unwrap();
        let request = issue(
            home.path(),
            Operation::Trash,
            &["/tmp/a".to_string()],
            "TEST",
        )
        .unwrap();
        // Wrong operation must fail and clean up the claim file.
        let _ = consume(
            home.path(),
            &request.token,
            Operation::Uninstall,
            &["/tmp/a".to_string()],
        );
        let leftovers: Vec<_> = std::fs::read_dir(approval_dir(home.path()))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains("claimed"))
            .collect();
        assert!(leftovers.is_empty(), "失败的消费不应留下声明文件");
    }
}
