use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::audit::state_dir;

const INDEX_VERSION: u32 = 2;
const MAX_AGE_SECONDS: i64 = 300;
const MAX_ENTRIES: usize = 20_000;

/// Validation data for a cached directory size.
///
/// `directory` covers the directory's own metadata, `entries` its immediate child
/// count and `newest_child` the newest mtime among those children. The child fields
/// are required because rewriting a file in place does not update its parent's mtime,
/// so a directory stamp alone would serve a stale size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub device: u64,
    pub inode: u64,
    pub modified_secs: i64,
    pub modified_nanos: i64,
    pub entries: u64,
    pub newest_child_secs: i64,
    pub newest_child_nanos: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedSize {
    pub stamp: Stamp,
    pub bytes: u64,
    measured_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct IndexFile {
    version: u32,
    entries: HashMap<String, CachedSize>,
}

/// Persistent size index.
///
/// Directory mtime changes whenever an entry is added, removed or renamed directly
/// inside it, so a stamp match means the child set is unchanged. Nested rewrites do
/// not bump the parent mtime, so a cached value can be stale for the size of deep
/// content; callers that need exact numbers after an operation should
/// [`invalidate`] the affected path.
pub struct SizeIndex {
    path: PathBuf,
    entries: Mutex<HashMap<String, CachedSize>>,
    dirty: Mutex<bool>,
}

/// Persisted set of subtrees whose cached sizes are no longer trusted.
///
/// The watcher runs in its own process, so the dirty markers must survive it:
/// a later `scan` invocation reads this file and recounts anything listed, then
/// clears the file.
pub fn dirty_manifest_path(home: &Path) -> PathBuf {
    state_dir(home).join("dirty.json")
}

pub fn load_dirty(home: &Path) -> Vec<PathBuf> {
    let path = dirty_manifest_path(home);
    if !path.exists() {
        return Vec::new();
    }
    let Ok(raw) = fs::read(&path) else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<String>>(&raw)
        .map(|paths| paths.into_iter().map(PathBuf::from).collect())
        .unwrap_or_default()
}

pub fn save_dirty(home: &Path, paths: &[PathBuf]) -> Result<()> {
    let path = dirty_manifest_path(home);
    if paths.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    let payload = serde_json::to_vec(
        &paths
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>(),
    )?;
    crate::safe_fs::atomic_write(&path, &payload)
}

impl SizeIndex {
    pub fn path_for(home: &Path) -> PathBuf {
        state_dir(home).join("index.json")
    }

    pub fn load(home: &Path) -> Self {
        let path = Self::path_for(home);
        let entries = Self::read(&path).unwrap_or_else(|error| {
            // A corrupt index must never block a scan; it is a cache, not state.
            eprintln!("warning: ignoring size index ({error})");
            HashMap::new()
        });
        SizeIndex {
            path,
            entries: Mutex::new(entries),
            dirty: Mutex::new(false),
        }
    }

    /// A new scan cannot prove continuous watcher coverage since an earlier scan.
    pub(crate) fn fresh_scan(home: &Path) -> Self {
        Self {
            path: Self::path_for(home),
            ..Self::empty()
        }
    }

    pub fn empty() -> Self {
        SizeIndex {
            path: PathBuf::new(),
            entries: Mutex::new(HashMap::new()),
            dirty: Mutex::new(false),
        }
    }

    fn read(path: &Path) -> Result<HashMap<String, CachedSize>> {
        if !path.exists() {
            return Ok(HashMap::new());
        }
        let raw = fs::read(path).with_context(|| format!("无法读取索引 {}", path.display()))?;
        let file: IndexFile = serde_json::from_slice(&raw)
            .with_context(|| format!("索引已损坏 {}", path.display()))?;
        if file.version != INDEX_VERSION {
            return Ok(HashMap::new());
        }
        Ok(file.entries)
    }

    pub fn get(&self, path: &Path, stamp: Stamp) -> Option<u64> {
        let key = path.display().to_string();
        let guard = self.entries.lock().ok()?;
        guard
            .get(&key)
            .filter(|entry| {
                let age = crate::session::now_unix().saturating_sub(entry.measured_at);
                entry.stamp == stamp && (0..MAX_AGE_SECONDS).contains(&age)
            })
            .map(|entry| entry.bytes)
    }

    pub fn insert(&self, path: &Path, stamp: Stamp, bytes: u64) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.insert(
                path.display().to_string(),
                CachedSize {
                    stamp,
                    bytes,
                    measured_at: crate::session::now_unix(),
                },
            );
            if let Ok(mut dirty) = self.dirty.lock() {
                *dirty = true;
            }
        }
    }

    pub fn invalidate(&self, path: &Path) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.remove(&path.display().to_string());
            if let Ok(mut dirty) = self.dirty.lock() {
                *dirty = true;
            }
        }
    }

    /// Writes the index when it changed. Failures are reported but never fatal.
    pub fn persist(&self) -> Result<()> {
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        let dirty = self.dirty.lock().map(|flag| *flag).unwrap_or(false);
        if !dirty {
            return Ok(());
        }
        let entries = {
            let guard = self
                .entries
                .lock()
                .map_err(|_| anyhow::anyhow!("索引锁已中毒"))?;
            if guard.len() > MAX_ENTRIES {
                let mut items: Vec<(&String, &CachedSize)> = guard.iter().collect();
                items.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.measured_at));
                items
                    .into_iter()
                    .take(MAX_ENTRIES)
                    .map(|(key, entry)| (key.clone(), entry.clone()))
                    .collect()
            } else {
                guard.clone()
            }
        };
        let file = IndexFile {
            version: INDEX_VERSION,
            entries,
        };
        let payload = serde_json::to_vec(&file)?;
        crate::safe_fs::atomic_write(&self.path, &payload)?;
        if let Ok(mut dirty) = self.dirty.lock() {
            *dirty = false;
        }
        Ok(())
    }
}

pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let mut entries = 0u64;
    let mut newest = (i64::MIN, 0i64);
    if let Ok(read_dir) = fs::read_dir(path) {
        for entry in read_dir.flatten() {
            entries += 1;
            if let Ok(child) = fs::symlink_metadata(entry.path()) {
                let key = (child.mtime(), child.mtime_nsec());
                if key > newest {
                    newest = key;
                }
            }
        }
    }
    Some(Stamp {
        device: meta.dev(),
        inode: meta.ino(),
        modified_secs: meta.mtime(),
        modified_nanos: meta.mtime_nsec(),
        entries,
        newest_child_secs: newest.0,
        newest_child_nanos: newest.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_disk() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("tree");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("a.bin"), b"x").unwrap();

        let stamp = stamp_of(&target).unwrap();
        {
            let index = SizeIndex::load(home.path());
            assert!(index.get(&target, stamp.clone()).is_none());
            index.insert(&target, stamp.clone(), 1234);
            index.persist().unwrap();
        }

        let reloaded = SizeIndex::load(home.path());
        assert_eq!(reloaded.get(&target, stamp), Some(1234));
    }

    #[test]
    fn stale_stamp_is_a_miss() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("tree");
        fs::create_dir_all(&target).unwrap();
        let stamp = stamp_of(&target).unwrap();

        let index = SizeIndex::load(home.path());
        index.insert(&target, stamp.clone(), 99);
        let mut other = stamp.clone();
        other.modified_nanos = other.modified_nanos.wrapping_add(1);
        assert_eq!(index.get(&target, other), None, "时间戳不同必须视为未命中");
    }

    #[test]
    fn expired_entry_is_a_miss_after_reload_even_with_the_same_stamp() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("tree");
        fs::create_dir(&target).unwrap();
        let stamp = stamp_of(&target).unwrap();
        let index = SizeIndex::load(home.path());
        index.insert(&target, stamp.clone(), 42);
        index
            .entries
            .lock()
            .unwrap()
            .get_mut(target.to_str().unwrap())
            .unwrap()
            .measured_at -= MAX_AGE_SECONDS;
        index.persist().unwrap();
        assert_eq!(SizeIndex::load(home.path()).get(&target, stamp), None);
    }

    #[test]
    fn corrupt_index_is_ignored() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("index.json"), b"{not json").unwrap();
        let index = SizeIndex::load(home.path());
        assert!(index.entries.lock().unwrap().is_empty());
    }

    #[test]
    fn version_mismatch_discards_entries() {
        let home = tempfile::tempdir().unwrap();
        let dir = state_dir(home.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.json"),
            serde_json::to_vec(&IndexFile {
                version: 999,
                entries: HashMap::new(),
            })
            .unwrap(),
        )
        .unwrap();
        let index = SizeIndex::load(home.path());
        assert!(index.entries.lock().unwrap().is_empty());
    }

    #[test]
    fn invalidate_marks_dirty() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("tree");
        fs::create_dir_all(&target).unwrap();
        let stamp = stamp_of(&target).unwrap();
        let index = SizeIndex::load(home.path());
        index.insert(&target, stamp.clone(), 10);
        index.invalidate(&target);
        assert!(index.get(&target, stamp.clone()).is_none());
    }
}
