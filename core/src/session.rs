use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::audit::{state_dir, write_json_atomic};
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
        let dir = state_dir(home);
        std::fs::create_dir_all(&dir)?;
        write_json_atomic(&dir.join("session.json"), self)
    }

    pub fn load(home: &std::path::Path) -> Result<Option<Self>> {
        let path = state_dir(home).join("session.json");
        if !path.exists() {
            return Ok(None);
        }
        let raw =
            std::fs::read(&path).with_context(|| format!("无法读取扫描会话 {}", path.display()))?;
        let session: ScanSession = serde_json::from_slice(&raw)
            .with_context(|| format!("扫描会话损坏，已停止清理: {}", path.display()))?;
        let age = now_unix() - session.created_at;
        if !(0..=SESSION_TTL_SECONDS).contains(&age) {
            return Ok(None);
        }
        Ok(Some(session))
    }

    pub fn require(home: &std::path::Path, session_id: Option<&str>) -> Result<Self> {
        let Some(session) = Self::load(home)? else {
            bail!("没有可用的扫描会话，请先执行 scan_dev_storage");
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
