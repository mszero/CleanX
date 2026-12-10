use anyhow::{Context, Result};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Write;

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

/// Takes an exclusive cross-process lock on `path`, creating it if needed.
///
/// The returned handle releases the lock when dropped. Used for read-modify-write
/// sequences on shared state, where two processes would otherwise discard each
/// other's changes.
pub fn exclusive_lock(path: &std::path::Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("无法打开锁文件 {}", path.display()))?;
    file.lock()
        .with_context(|| format!("无法获取锁 {}", path.display()))?;
    Ok(file)
}

/// Cross-process lock so two `cleanx` invocations cannot interleave writes.
fn audit_lock(home: &std::path::Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    let path = state_dir(home).join("audit.lock");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("无法打开审计锁 {}", path.display()))?;
    file.lock()
        .with_context(|| format!("无法获取审计锁 {}", path.display()))?;
    Ok(file)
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
        // Build the whole line first so concurrent writers cannot interleave a
        // JSON object with another process's bytes inside a single record.
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        let _guard = audit_lock(&self.home)?;
        self.file.write_all(line.as_bytes())?;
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

/// Reads the newest `limit` entries without loading the whole log.
///
/// The file is scanned backwards in fixed-size chunks so a long audit log costs
/// the same as a short one, then the newest complete lines are parsed.
pub fn read_audit(home: &std::path::Path, limit: usize) -> Result<Vec<AuditEntry>> {
    use std::collections::VecDeque;
    use std::io::{Read, Seek, SeekFrom};

    let path = audit_path(home);
    if !path.exists() || limit == 0 {
        return Ok(Vec::new());
    }

    let mut file = File::open(&path)?;
    let total = file.metadata()?.len();
    if total == 0 {
        return Ok(Vec::new());
    }

    const CHUNK: u64 = 64 * 1024;
    let mut cursor = total;
    let mut pending: Vec<u8> = Vec::new();
    let mut newest_first: VecDeque<AuditEntry> = VecDeque::new();

    while cursor > 0 && newest_first.len() < limit {
        let read_size = CHUNK.min(cursor);
        cursor -= read_size;
        file.seek(SeekFrom::Start(cursor))?;
        let mut chunk = vec![0u8; read_size as usize];
        file.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&pending);
        pending.clear();

        let mut segments: Vec<&[u8]> = chunk.split(|byte| *byte == b'\n').collect();
        // At the start of the file the first segment is a whole line; otherwise it
        // is the tail of a line that begins in an earlier chunk.
        if cursor > 0 {
            pending = segments[0].to_vec();
            segments.remove(0);
        }

        for line in segments.iter().rev() {
            if newest_first.len() >= limit {
                break;
            }
            if line.iter().all(|byte| byte.is_ascii_whitespace()) {
                continue;
            }
            if let Ok(entry) = serde_json::from_slice::<AuditEntry>(line) {
                newest_first.push_back(entry);
            }
        }
    }

    Ok(newest_first.into_iter().collect())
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

#[cfg(test)]
mod streaming_tests {
    use super::*;

    fn entry(index: usize) -> AuditEntry {
        AuditEntry {
            timestamp: format!("2026-01-01T00:00:{:02}Z", index % 60),
            source: "TEST".into(),
            action: "MOVE_TO_TRASH".into(),
            target_path: format!("/tmp/file-{index}"),
            rule_id: "test".into(),
            reclaimed_bytes: index as u64,
            session_id: "s".into(),
            phase: PHASE_SUCCESS.into(),
            operation_id: format!("op-{index}"),
        }
    }

    #[test]
    fn reads_newest_entries_from_a_large_log() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let path = audit_path(home.path());

        let mut body = String::new();
        for i in 0..20_000 {
            body.push_str(&serde_json::to_string(&entry(i)).unwrap());
            body.push('\n');
        }
        std::fs::write(&path, body).unwrap();

        let entries = read_audit(home.path(), 20).unwrap();
        assert_eq!(entries.len(), 20);
        assert_eq!(entries[0].operation_id, "op-19999", "最新一条应排在最前");
        assert_eq!(entries[19].operation_id, "op-19980");
    }

    #[test]
    fn handles_file_smaller_than_one_chunk() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let mut body = String::new();
        for i in 0..3 {
            body.push_str(&serde_json::to_string(&entry(i)).unwrap());
            body.push('\n');
        }
        std::fs::write(audit_path(home.path()), body).unwrap();

        let entries = read_audit(home.path(), 10).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].operation_id, "op-2");
    }

    #[test]
    fn ignores_a_trailing_partial_line() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let mut body = serde_json::to_string(&entry(1)).unwrap();
        body.push('\n');
        body.push_str("{\"timestamp\":\"broken");
        std::fs::write(audit_path(home.path()), body).unwrap();

        let entries = read_audit(home.path(), 10).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].operation_id, "op-1");
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn concurrent_writers_produce_well_formed_lines() {
        let home = Arc::new(tempfile::tempdir().unwrap());
        let handles: Vec<_> = (0..8)
            .map(|worker| {
                let home = home.clone();
                std::thread::spawn(move || {
                    let mut log = AuditLog::open(home.path()).unwrap();
                    for i in 0..25 {
                        log.transition(
                            "TEST",
                            "MOVE_TO_TRASH",
                            PHASE_SUCCESS,
                            &format!("op-{worker}-{i}"),
                            std::path::Path::new("/tmp/x"),
                            i as u64,
                        )
                        .unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let raw = std::fs::read_to_string(audit_path(home.path())).unwrap();
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(lines.len(), 200, "每一条记录都必须完整写入");
        for line in lines {
            serde_json::from_str::<AuditEntry>(line).expect("每一行都应是合法 JSON");
        }
    }
}
