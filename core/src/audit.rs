use anyhow::{Context, Result};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use crate::model::AuditEntry;

pub fn state_dir(home: &std::path::Path) -> PathBuf {
    home.join(".cleanx")
}

pub fn audit_path(home: &std::path::Path) -> PathBuf {
    state_dir(home).join("audit.jsonl")
}

pub struct AuditLog {
    file: File,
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
        Ok(AuditLog { file })
    }

    pub fn record(&mut self, entry: &AuditEntry) -> Result<()> {
        let line = serde_json::to_string(entry)?;
        self.file.write_all(line.as_bytes())?;
        self.file.write_all(b"\n")?;
        self.file.flush()?;
        Ok(())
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
    let parent = path.parent().context("目标文件缺少父目录")?;
    fs::create_dir_all(parent)?;
    let unique = format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("state"),
        std::process::id(),
        crate::session::now_unix()
    );
    let tmp = parent.join(unique);
    let payload = serde_json::to_vec_pretty(value)?;
    {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&payload)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}
