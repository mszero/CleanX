use anyhow::{Context, Result};
use notify::event::{EventKind, ModifyKind, RenameMode};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::size_cache::SizeIndex;

/// Paths whose cached size must be recomputed, fed by FSEvents.
///
/// A dropped batch is recorded as its reported root, which is deliberately wider
/// than the actual change: rescanning a larger subtree is cheap compared to serving
/// a stale size.
#[derive(Default)]
pub struct DirtySet {
    roots: Mutex<HashSet<PathBuf>>,
}

impl DirtySet {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn mark(&self, path: &Path) {
        if let Ok(mut guard) = self.roots.lock() {
            guard.insert(path.to_path_buf());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.roots
            .lock()
            .map(|guard| guard.is_empty())
            .unwrap_or(true)
    }

    /// True when a cached size for `path` can no longer be trusted.
    ///
    /// Either the marked root contains `path` (a change anywhere under it), or the
    /// change happened deeper than `path` (a nested rewrite, which does not update
    /// the ancestor's own directory stamp).
    pub fn contains_ancestor_of(&self, path: &Path) -> bool {
        let Ok(guard) = self.roots.lock() else {
            return false;
        };
        guard
            .iter()
            .any(|root| path == root || path.starts_with(root) || root.starts_with(path))
    }

    /// Removes and returns every recorded root.
    pub fn take(&self) -> Vec<PathBuf> {
        self.roots
            .lock()
            .map(|mut guard| guard.drain().collect())
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.roots.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

pub struct WatchHandle {
    _watcher: RecommendedWatcher,
    pub dirty: Arc<DirtySet>,
}

/// Starts an FSEvents-backed watcher for `roots`.
///
/// Events are collapsed into a set of dirty roots rather than applied one by one:
/// a single build can emit thousands of events, and the index only needs to know
/// which subtrees are no longer trustworthy.
pub fn start(roots: &[PathBuf], index: Arc<SizeIndex>) -> Result<WatchHandle> {
    let dirty = DirtySet::new();
    let sink = dirty.clone();
    let (tx, rx) = channel::<notify::Result<Event>>();

    let mut watcher = notify::recommended_watcher(move |result| {
        let _ = tx.send(result);
    })
    .context("无法创建文件系统监听器")?;

    for root in roots {
        if root.is_dir() {
            watcher
                .watch(root, RecursiveMode::Recursive)
                .with_context(|| format!("无法监听 {}", root.display()))?;
        }
    }

    std::thread::Builder::new()
        .name("cleanx-watch".to_string())
        .spawn(move || {
            for result in rx {
                match result {
                    Ok(event) => handle_event(&event, &sink, &index),
                    Err(_) => sink.mark(Path::new("/")),
                }
            }
        })
        .context("无法启动监听线程")?;

    Ok(WatchHandle {
        _watcher: watcher,
        dirty,
    })
}

fn handle_event(event: &Event, sink: &DirtySet, index: &SizeIndex) {
    if event.need_rescan() {
        sink.mark(Path::new("/"));
        return;
    }
    if is_invalidation(&event.kind) {
        // A dropped or rescan-required batch reports a root, not a file.
        for path in &event.paths {
            sink.mark(path);
        }
        return;
    }

    for path in &event.paths {
        // The cached value belongs to the item's own directory. For a file event the
        // parent's stamp already changes, but marking explicitly keeps the index
        // correct even if a filesystem reports paths that are already replaced.
        if let Some(parent) = path.parent() {
            sink.mark(parent);
            index.invalidate(parent);
        }
        if path.is_dir() {
            sink.mark(path);
            index.invalidate(path);
        }
    }
}

fn is_invalidation(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Other
            | EventKind::Any
            | EventKind::Modify(ModifyKind::Name(RenameMode::Any | RenameMode::Other))
            | EventKind::Modify(ModifyKind::Any | ModifyKind::Other)
    )
}

/// Blocks until the first event arrives, used by tests and the CLI to avoid racing
/// the watcher during start-up.
pub fn wait_for_first_event(handle: &WatchHandle, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !handle.dirty.is_empty() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;

    fn index_for(home: &Path) -> Arc<SizeIndex> {
        Arc::new(SizeIndex::load(home))
    }

    #[test]
    fn dirty_set_tracks_ancestors() {
        let set = DirtySet::new();
        set.mark(Path::new("/tmp/a/b"));
        assert!(set.contains_ancestor_of(Path::new("/tmp/a/b/c")));
        assert!(
            set.contains_ancestor_of(Path::new("/tmp/a")),
            "变更发生在更深层"
        );
        assert!(!set.contains_ancestor_of(Path::new("/tmp/a/bc")));
        assert_eq!(set.take(), vec![PathBuf::from("/tmp/a/b")]);
        assert!(set.is_empty());
    }

    #[test]
    fn dropped_batch_is_treated_as_invalidation() {
        let sink = DirtySet::new();
        let home = tempfile::tempdir().unwrap();
        let index = index_for(home.path());
        let event = Event::new(EventKind::Any).add_path(PathBuf::from("/tmp/root"));
        handle_event(&event, &sink, &index);
        assert!(sink.contains_ancestor_of(Path::new("/tmp/root/child")));
    }

    #[test]
    fn file_changes_mark_the_parent_directory() {
        let sink = DirtySet::new();
        let home = tempfile::tempdir().unwrap();
        let index = index_for(home.path());
        let event = Event::new(EventKind::Create(notify::event::CreateKind::File))
            .add_path(PathBuf::from("/tmp/proj/node_modules/a.js"));
        handle_event(&event, &sink, &index);
        assert!(sink.contains_ancestor_of(Path::new("/tmp/proj/node_modules")));
    }

    #[test]
    fn watcher_reports_a_change() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("watched");
        fs::create_dir_all(&root).unwrap();
        let index = index_for(home.path());
        let handle = start(std::slice::from_ref(&root), index).expect("watcher starts");

        fs::write(root.join("a.txt"), b"x").unwrap();

        assert!(
            wait_for_first_event(&handle, Duration::from_secs(5)),
            "写入后应收到事件"
        );
        assert!(!handle.dirty.take().is_empty());
    }

    #[test]
    fn invalidates_the_index_for_touched_paths() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("proj");
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::write(root.join("node_modules/a.js"), b"x").unwrap();

        let index = Arc::new(SizeIndex::load(home.path()));
        let stamp = crate::size_cache::stamp_of(&root.join("node_modules")).unwrap();
        index.insert(&root.join("node_modules"), stamp, 42);

        let handle = start(std::slice::from_ref(&root), index.clone()).expect("watcher starts");
        fs::write(root.join("node_modules/b.js"), b"y").unwrap();
        assert!(wait_for_first_event(&handle, Duration::from_secs(5)));

        // The event handler invalidates immediately, independent of the async scan.
        std::thread::sleep(Duration::from_millis(300));
        let current = crate::size_cache::stamp_of(&root.join("node_modules")).unwrap();
        assert_eq!(
            index.get(&root.join("node_modules"), current),
            None,
            "被修改的目录不应再命中缓存"
        );
    }
}
