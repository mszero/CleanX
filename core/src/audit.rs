use anyhow::{Context, Result};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use crate::model::AuditEntry;
use crate::session::now_rfc3339;

pub const PHASE_PREPARE: &str = "PREPARE";
pub const PHASE_SUCCESS: &str = "SUCCESS";
pub const PHASE_FAILED: &str = "FAILED";

pub fn state_dir(home: &std::path::Path) -> PathBuf {
    home.join(".cleanx")
}

pub fn audit_path(home: &std::path::Path) -> PathBuf {
    state_dir(home).join("audit.jsonl")
}

pub struct AuditLog {
    file: File,
    home: PathBuf,
}

impl AuditLog {
    pub fn open(home: &std::path::Path) -> Result<Self> {
        let dir = state_dir(home);
        fs::create_dir_all(&dir).with_context(|| format!("无法创建状态目录 {}", dir.display()))?;
        let path = audit_path(home);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .with_context(|| format!("无法写入审计日志 {}", path.display()))?;
        Ok(AuditLog {
            file,
            home: home.to_path_buf(),
        })
    }

    pub fn record(&mut self, entry: &AuditEntry) -> Result<()> {
        self.write(entry)
    }

    fn write(&mut self, entry: &AuditEntry) -> Result<()> {
        let line = serde_json::to_string(entry)?;
        self.file.write_all(line.as_bytes())?;
        self.file.write_all(b"\n")?;
        self.file.flush()?;
        self.file.sync_data()?;
        Ok(())
    }

    pub fn transition(
        &mut self,
        source: &str,
        action: &str,
        phase: &str,
        operation_id: &str,
        path: &std::path::Path,
        bytes: u64,
    ) -> Result<()> {
        let entry = AuditEntry {
            timestamp: now_rfc3339(),
            source: source.to_string(),
            action: action.to_string(),
            target_path: path.display().to_string(),
            rule_id: operation_id.to_string(),
            reclaimed_bytes: bytes,
            session_id: String::new(),
            phase: phase.to_string(),
            operation_id: operation_id.to_string(),
        };
        self.write(&entry)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn transition_with_session(
        &mut self,
        source: &str,
        action: &str,
        phase: &str,
        operation_id: &str,
        path: &std::path::Path,
        bytes: u64,
        session_id: &str,
    ) -> Result<()> {
        let entry = AuditEntry {
            timestamp: now_rfc3339(),
            source: source.to_string(),
            action: action.to_string(),
            target_path: path.display().to_string(),
            rule_id: operation_id.to_string(),
            reclaimed_bytes: bytes,
            session_id: session_id.to_string(),
            phase: phase.to_string(),
            operation_id: operation_id.to_string(),
        };
        self.write(&entry)
    }

    pub fn home(&self) -> &std::path::Path {
        &self.home
    }
}

pub fn read_audit(home: &std::path::Path, limit: usize) -> Result<Vec<AuditEntry>> {
    let path = audit_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let file = File::open(&path)?;
    let mut entries = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<AuditEntry>(&line) {
            entries.push(entry);
        }
    }
    if entries.len() > limit {
        entries = entries.split_off(entries.len() - limit);
    }
    entries.reverse();
    Ok(entries)
}

pub fn write_json_atomic<T: Serialize>(path: &std::path::Path, value: &T) -> Result<()> {
    let payload = serde_json::to_vec_pretty(value)?;
    crate::safe_fs::atomic_write(path, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn transactions_are_ordered_and_parsable() {
        let home = tempfile::tempdir().unwrap();
        let mut log = AuditLog::open(home.path()).unwrap();
        log.transition(
            "TEST",
            "APFS_DEDUP",
            PHASE_PREPARE,
            "op-1",
            std::path::Path::new("/tmp/a"),
            10,
        )
        .unwrap();
        log.transition(
            "TEST",
            "APFS_DEDUP",
            PHASE_SUCCESS,
            "op-1",
            std::path::Path::new("/tmp/a"),
            10,
        )
        .unwrap();

        let entries = read_audit(home.path(), 10).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].phase, PHASE_SUCCESS);
        assert_eq!(entries[1].phase, PHASE_PREPARE);
        assert!(entries.iter().all(|entry| entry.operation_id == "op-1"));
    }

    #[test]
    fn unwritable_audit_reports_error() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        fs::create_dir_all(&dir).unwrap();
        let path = audit_path(home.path());
        fs::write(&path, b"").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();

        let result = AuditLog::open(home.path());

        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(result.is_err());
    }
}
