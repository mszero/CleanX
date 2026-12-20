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
    #[serde(default)]
    pub identity: Option<crate::safe_fs::FileIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSession {
    pub session_id: String,
    pub created_at: i64,
    /// Sub-second creation timestamp, used to order scans that share a second.
    #[serde(default)]
    pub created_at_nanos: u128,
    pub roots: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub workspace_signatures: std::collections::HashMap<String, String>,
    pub items: Vec<SessionItem>,
}

fn creation_key(seconds: i64, nanos: u128) -> u128 {
    nanos.max(seconds.max(0) as u128 * 1_000_000_000)
}

impl ScanSession {
    pub fn from_report(report: &ScanReport) -> Self {
        ScanSession {
            session_id: report.session_id.clone(),
            created_at: now_unix(),
            created_at_nanos: now_unix_nanos(),
            workspace_signatures: Default::default(),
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
                    identity: None,
                })
                .collect(),
        }
    }

    pub fn save(&self, home: &std::path::Path) -> Result<()> {
        validate_session_id(&self.session_id)?;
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
        let age = now_unix().saturating_sub(session.created_at);
        if !(0..=SESSION_TTL_SECONDS).contains(&age) {
            return Ok(None);
        }
        Ok(Some(session))
    }

    fn creation_key(&self) -> u128 {
        creation_key(self.created_at, self.created_at_nanos)
    }

    /// Only use the prefix to order candidates. Selected files are always
    /// fully decoded and TTL-checked, including after an interrupted write.
    fn ordering_hint(path: &std::path::Path) -> Option<u128> {
        use std::io::Read;
        #[derive(Deserialize)]
        struct Header {
            created_at: i64,
            created_at_nanos: u128,
        }

        // Current sessions write three scalar fields before the roots array.
        // Nonstandard/legacy layouts fall back to the complete decoder.
        let mut prefix = [0u8; 512];
        let n = std::fs::File::open(path).ok()?.read(&mut prefix).ok()?;
        if let Some((end, _)) = prefix[..n]
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == b',')
            .nth(2)
        {
            prefix[end] = b'}';
            if let Ok(header) = serde_json::from_slice::<Header>(&prefix[..=end]) {
                return Some(creation_key(header.created_at, header.created_at_nanos));
            }
        }
        Self::read_file(path)
            .ok()
            .flatten()
            .map(|session| session.creation_key())
    }

    pub fn recent(home: &std::path::Path, limit: usize) -> Result<Vec<Self>> {
        let dir = sessions_dir(home);
        let mut paths = Vec::new();
        if limit == 0 {
            return Ok(Vec::new());
        }
        if dir.exists() {
            for entry in std::fs::read_dir(&dir)?.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    if let Some(key) = Self::ordering_hint(&path) {
                        paths.push((key, path));
                    }
                }
            }
        }
        paths.sort_by(|a, b| b.cmp(a));
        let mut sessions = Vec::new();
        for (_, path) in paths {
            if let Ok(Some(session)) = Self::read_file(&path) {
                if path.file_stem().and_then(|s| s.to_str()) != Some(&session.session_id) {
                    continue;
                }
                sessions.push(session);
                if sessions.len() == limit {
                    break;
                }
            }
        }
        if sessions.is_empty() {
            if let Some(legacy) = Self::read_file(&state_dir(home).join("session.json"))? {
                sessions.push(legacy);
            }
        }
        Ok(sessions)
    }

    /// Loads the most recent valid session, regardless of its identifier.
    pub fn load(home: &std::path::Path) -> Result<Option<Self>> {
        Ok(Self::recent(home, 1)?.pop())
    }

    pub fn require(home: &std::path::Path, session_id: Option<&str>) -> Result<Self> {
        let session = match session_id {
            // Look the identifier up directly so concurrent scans cannot invalidate it.
            Some(expected) => {
                validate_session_id(expected)?;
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

    pub fn approval_scope(&self, ids: &[String]) -> Result<String> {
        use std::io::{BufWriter, Write};
        let lookup = self.lookup(ids.len());
        let mut items = ids
            .iter()
            .map(|id| {
                let item = lookup(id).context("批准项目不在扫描会话内")?;
                anyhow::ensure!(item.identity.is_some(), "扫描缺少目标身份，请重新扫描");
                Ok(item)
            })
            .collect::<Result<Vec<_>>>()?;
        items.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        // Keep the exact sorted JSON byte stream without allocating a second
        // copy of the entire selection (including all paths and identities).
        let digest = if items.len() <= 16 {
            // Tiny payloads are faster to hash directly than via an I/O buffer.
            blake3::hash(&serde_json::to_vec(&items)?)
        } else {
            let mut hash = blake3::Hasher::new();
            {
                let mut writer = BufWriter::new(&mut hash);
                serde_json::to_writer(&mut writer, &items)?;
                writer.flush()?;
            }
            hash.finalize()
        };
        Ok(format!("selection={digest}"))
    }

    /// Index borrowed IDs once for batches. Small requests avoid the allocation.
    /// Preserve item()'s first-match semantics and the caller's processing order.
    pub fn lookup<'a>(&'a self, requests: usize) -> impl Fn(&str) -> Option<&'a SessionItem> + 'a {
        let index = (requests > 16 && self.items.len() > 32).then(|| {
            let mut by_id = std::collections::HashMap::with_capacity(self.items.len());
            for item in &self.items {
                by_id.entry(item.id.as_str()).or_insert(item);
            }
            by_id
        });
        move |id| match &index {
            Some(items) => items.get(id).copied(),
            None => self.item(id),
        }
    }

    pub fn item(&self, id: &str) -> Option<&SessionItem> {
        self.items.iter().find(|item| item.id == id)
    }
}

fn validate_session_id(id: &str) -> Result<()> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        bail!("扫描会话标识无效，请重新扫描");
    }
    Ok(())
}

pub fn sessions_dir_for(home: &std::path::Path) -> std::path::PathBuf {
    sessions_dir(home)
}

fn sessions_dir(home: &std::path::Path) -> std::path::PathBuf {
    state_dir(home).join("sessions")
}

/// Keeps the newest sessions and drops older ones so the directory stays small.
///
/// Ordering uses the sub-second `created_at_nanos`: several scans can land in the
/// same second, and on a second-granularity timestamp the comparison is a tie, so
/// the wrong file gets evicted. Anything unreadable ranks oldest and is removed
/// first rather than occupying a slot.
pub const PRUNE_KEEP: usize = 64;

fn prune_sessions(home: &std::path::Path) {
    // 8 was too tight: a burst of concurrent scans evicted the sessions a caller
    // was about to act on. A session file is a few KB, so 64 costs well under a
    // megabyte while leaving room for parallel automation.
    const KEEP: usize = PRUNE_KEEP;
    let dir = sessions_dir(home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    if paths.len() <= KEEP {
        return;
    }
    let mut files: Vec<_> = paths
        .into_iter()
        .map(|path| {
            let key = std::fs::read(&path)
                .ok()
                .and_then(|raw| serde_json::from_slice::<ScanSession>(&raw).ok())
                .map(|session| session.creation_key())
                .unwrap_or(0);
            (key, path)
        })
        .collect();
    // Newest first; ties broken by name so the order is deterministic.
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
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

/// RFC 3339 UTC timestamp with millisecond precision.
///
/// Implemented directly on `SystemTime` so the crate tree does not need a
/// calendar library for a single formatting call.
///
/// A clock set before the Unix epoch is reported explicitly rather than silently
/// mapped to 1970: an audit record claiming 1970 looks legitimate and would
/// corrupt the ordering that the log is meant to support.
pub fn now_rfc3339() -> String {
    // Signed seconds since the epoch: the civil conversion handles negatives, so a
    // pre-1970 clock yields a real date instead of a fabricated 1970 timestamp.
    let (secs, millis) = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(now) => (now.as_secs() as i64, now.subsec_millis()),
        Err(error) => (
            -(error.duration().as_secs() as i64),
            error.duration().subsec_millis(),
        ),
    };
    let days = secs.div_euclid(86_400);
    let seconds_of_day = secs.rem_euclid(86_400) as u64;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        seconds_of_day / 3600,
        (seconds_of_day % 3600) / 60,
        seconds_of_day % 60
    )
}

pub fn civil_for_test(days: i64) -> (i64, u32, u32) {
    civil_from_days(days)
}

/// Howard Hinnant's days-to-civil conversion, valid for the Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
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
            created_at_nanos: now_unix_nanos(),
            workspace_signatures: Default::default(),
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
                created_at_nanos: now_unix_nanos(),
                workspace_signatures: Default::default(),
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

#[cfg(test)]
mod timestamp_tests {
    use super::*;

    #[test]
    fn civil_dates_match_known_values() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
        // 2028 is a leap year.
        assert_eq!(civil_from_days(21_243), (2028, 2, 29));
        assert_eq!(civil_from_days(21_246), (2028, 3, 3));
    }

    #[test]
    fn rfc3339_shape_is_stable() {
        let now = now_rfc3339();
        assert_eq!(now.len(), 24, "形如 2026-01-01T00:00:00.000Z");
        assert!(now.ends_with('Z'));
        assert_eq!(&now[4..5], "-");
        assert_eq!(&now[10..11], "T");
        assert_eq!(&now[19..20], ".");
    }
}

#[cfg(test)]
mod pre_epoch_tests {
    use super::*;

    #[test]
    fn civil_conversion_handles_dates_before_1970() {
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(-365), (1969, 1, 1));
        assert_eq!(civil_from_days(-366), (1968, 12, 31));
        assert_eq!(civil_from_days(-1_096), (1967, 1, 1));
    }

    #[test]
    fn negative_seconds_floor_toward_the_right_day() {
        // -1 second is still 1969-12-31, not 1970-01-01.
        let secs: i64 = -1;
        assert_eq!(secs.div_euclid(86_400), -1);
        assert_eq!(secs.rem_euclid(86_400), 86_399);
    }
}

#[cfg(test)]
mod pruning {
    use super::*;

    fn write_session(home: &std::path::Path, id: &str, created: i64, nanos: u128) {
        let dir = sessions_dir(home);
        std::fs::create_dir_all(&dir).unwrap();
        let session = ScanSession {
            session_id: id.to_string(),
            created_at: created,
            created_at_nanos: nanos,
            workspace_signatures: Default::default(),
            roots: Vec::new(),
            items: Vec::new(),
        };
        crate::safe_fs::atomic_write(
            &dir.join(format!("{id}.json")),
            &serde_json::to_vec(&session).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn prunes_the_oldest_not_an_arbitrary_file() {
        let home = tempfile::tempdir().unwrap();
        // Same second for all of them, as happens when scans run back to back.
        // One more than the limit, so exactly one must be evicted.
        let base = 1_800_000_000i64;
        let total = crate::session::PRUNE_KEEP + 1;
        for i in 0..total as u128 {
            write_session(home.path(), &format!("id{i:02}"), base, (i + 1) * 1_000_000);
        }
        prune_sessions(home.path());

        let kept: Vec<String> = std::fs::read_dir(sessions_dir(home.path()))
            .unwrap()
            .flatten()
            .map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .trim_end_matches(".json")
                    .to_string()
            })
            .collect();
        assert_eq!(kept.len(), crate::session::PRUNE_KEEP, "保留数量");
        assert!(
            !kept.iter().any(|k| k == "id00"),
            "最旧的会话应被驱逐，实际保留 {kept:?}"
        );
        assert!(kept.iter().any(|k| k == "id01"), "次新的会话应保留");
    }

    #[test]
    fn unreadable_entries_are_removed_first() {
        let home = tempfile::tempdir().unwrap();
        let dir = sessions_dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("broken.json"), b"{not json").unwrap();
        let base = 1_800_000_000i64;
        for i in 0..(crate::session::PRUNE_KEEP as u128 + 1) {
            write_session(home.path(), &format!("ok{i:02}"), base, (i + 1) * 1_000_000);
        }
        prune_sessions(home.path());
        assert!(!dir.join("broken.json").exists(), "损坏的会话应被清理");
    }
}

#[cfg(test)]
mod keep_limit {
    use super::*;

    #[test]
    fn concurrent_burst_does_not_evict_live_sessions() {
        let home = tempfile::tempdir().unwrap();
        let base = 1_800_000_000i64;
        // 20 scans, matching a burst of parallel automation.
        for i in 0..20u128 {
            let dir = sessions_dir(home.path());
            std::fs::create_dir_all(&dir).unwrap();
            let session = ScanSession {
                session_id: format!("s{i:02}"),
                created_at: base,
                created_at_nanos: (i + 1) * 1_000_000,
                workspace_signatures: Default::default(),
                roots: Vec::new(),
                items: Vec::new(),
            };
            crate::safe_fs::atomic_write(
                &dir.join(format!("s{i:02}.json")),
                &serde_json::to_vec(&session).unwrap(),
            )
            .unwrap();
            prune_sessions(home.path());
        }
        let kept = std::fs::read_dir(sessions_dir(home.path()))
            .unwrap()
            .count();
        assert_eq!(kept, 20, "20 个并发扫描的会话都应保留");
    }
}
