use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::audit::state_dir;
use crate::model::{Category, ScanReport};

pub const SESSION_TTL_SECONDS: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionItem {
    pub id: String,
    pub path: String,
    pub rule_id: String,
    pub category: Category,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSession {
    pub session_id: String,
    pub created_at: i64,
    pub roots: Vec<String>,
    pub items: Vec<SessionItem>,
}

impl ScanSession {
    pub fn from_report(report: &ScanReport) -> Self {
        ScanSession {
            session_id: report.session_id.clone(),
            created_at: now_unix(),
            roots: report.roots.clone(),
            items: report
                .items
                .iter()
                .map(|item| SessionItem {
                    id: item.id.clone(),
                    path: item.path.clone(),
                    rule_id: item.rule_id.clone(),
                    category: item.category,
                    size_bytes: item.size_bytes,
                })
                .collect(),
        }
    }

    pub fn save(&self, home: &std::path::Path) -> Result<()> {
        let dir = sessions_dir(home);
        std::fs::create_dir_all(&dir)?;
        let mut body = serde_json::to_vec_pretty(self)?;
        body.push(b'\n');
        crate::safe_fs::atomic_write(&dir.join(format!("{}.json", self.session_id)), &body)?;
        prune_sessions(home);
        Ok(())
    }

    fn read_file(path: &std::path::Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let raw =
            std::fs::read(path).with_context(|| format!("无法读取扫描会话 {}", path.display()))?;
        let session: ScanSession = serde_json::from_slice(&raw)
            .with_context(|| format!("扫描会话损坏，已停止清理: {}", path.display()))?;
        let age = now_unix() - session.created_at;
        if !(0..=SESSION_TTL_SECONDS).contains(&age) {
            return Ok(None);
        }
        Ok(Some(session))
    }

    /// Loads the most recent valid session, regardless of its identifier.
    pub fn load(home: &std::path::Path) -> Result<Option<Self>> {
        let dir = sessions_dir(home);
        let mut newest: Option<Self> = None;
        let entries: Vec<_> = if dir.exists() {
            std::fs::read_dir(&dir)?.flatten().collect()
        } else {
            Vec::new()
        };
        for entry in entries {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            if let Ok(Some(session)) = Self::read_file(&path) {
                if newest
                    .as_ref()
                    .map(|current| session.created_at > current.created_at)
                    .unwrap_or(true)
                {
                    newest = Some(session);
                }
            }
        }
        if newest.is_none() {
            // Older versions stored a single session.json at the state root.
            newest = Self::read_file(&state_dir(home).join("session.json"))?;
        }
        Ok(newest)
    }

    pub fn require(home: &std::path::Path, session_id: Option<&str>) -> Result<Self> {
        let session = match session_id {
            // Look the identifier up directly so concurrent scans cannot invalidate it.
            Some(expected) => {
                Self::read_file(&sessions_dir(home).join(format!("{expected}.json")))?
                    .or_else(|| {
                        Self::read_file(&state_dir(home).join("session.json"))
                            .ok()
                            .flatten()
                            .filter(|session| session.session_id == expected)
                    })
                    .ok_or_else(|| anyhow::anyhow!("扫描会话不存在或已过期，请重新扫描"))?
            }
            None => Self::load(home)?
                .ok_or_else(|| anyhow::anyhow!("没有可用的扫描会话，请先执行 scan_dev_storage"))?,
        };
        if let Some(expected) = session_id {
            if session.session_id != expected {
                bail!("扫描会话不匹配，请重新扫描");
            }
        }
        Ok(session)
    }

    pub fn item(&self, id: &str) -> Option<&SessionItem> {
        self.items.iter().find(|item| item.id == id)
    }
}

fn sessions_dir(home: &std::path::Path) -> std::path::PathBuf {
    state_dir(home).join("sessions")
}

/// Keeps the newest sessions and drops expired ones so the directory stays small.
fn prune_sessions(home: &std::path::Path) {
    const KEEP: usize = 8;
    let dir = sessions_dir(home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(i64, std::path::PathBuf)> = entries
        .flatten()
        .map(|entry| {
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or(0);
            (modified, entry.path())
        })
        .collect();
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in files.into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod legacy_tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_single_session_file_still_loads() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        fs::create_dir_all(&dir).unwrap();
        let session = ScanSession {
            session_id: "legacy-1".into(),
            created_at: now_unix(),
            roots: vec![],
            items: vec![],
        };
        fs::write(
            dir.join("session.json"),
            serde_json::to_vec(&session).unwrap(),
        )
        .unwrap();

        let loaded = ScanSession::load(home.path()).unwrap().unwrap();
        assert_eq!(loaded.session_id, "legacy-1");
        let required = ScanSession::require(home.path(), Some("legacy-1")).unwrap();
        assert_eq!(required.session_id, "legacy-1");
    }

    #[test]
    fn concurrent_sessions_are_kept_side_by_side() {
        let home = tempfile::tempdir().unwrap();
        for id in ["a", "b", "c"] {
            ScanSession {
                session_id: id.into(),
                created_at: now_unix(),
                roots: vec![],
                items: vec![],
            }
            .save(home.path())
            .unwrap();
        }
        for id in ["a", "b", "c"] {
            assert!(ScanSession::require(home.path(), Some(id)).is_ok());
        }
    }
}
