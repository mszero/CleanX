use jwalk::WalkDir;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

/// Allocated size of a file or directory tree, always recomputed.
///
/// Callers that can tolerate a cached value should use [`dir_size_indexed`], which
/// honours `~/.cleanx/index.json`.
pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_file() || meta.file_type().is_symlink() {
            return allocated_bytes(&meta);
        }
    }

    WalkDir::new(path)
        .skip_hidden(false)
        .follow_links(false)
        .parallelism(crate::pool::parallelism())
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| allocated_bytes(&meta))
        .sum()
}

/// Size using the persistent index when the stamp still matches.
///
/// Returns `(bytes, reused)` so callers can report how much work was skipped.
pub fn dir_size_indexed(index: &crate::size_cache::SizeIndex, path: &Path) -> (u64, bool) {
    if !path.exists() {
        return (0, false);
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_file() || meta.file_type().is_symlink() {
            return (allocated_bytes(&meta), false);
        }
    }
    if let Some(stamp) = crate::size_cache::stamp_of(path) {
        if let Some(bytes) = index.get(path, stamp.clone()) {
            return (bytes, true);
        }
        let bytes = dir_size(path);
        index.insert(path, stamp, bytes);
        return (bytes, false);
    }
    (dir_size(path), false)
}

fn allocated_bytes(meta: &fs::Metadata) -> u64 {
    let blocks = meta.blocks().saturating_mul(512);
    if blocks > 0 {
        blocks.min(meta.len().max(blocks))
    } else {
        meta.len()
    }
}

pub fn modified_at(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

pub fn newest_mtime(paths: &[&Path]) -> Option<SystemTime> {
    paths.iter().filter_map(|path| modified_at(path)).max()
}

pub fn age_in_days(time: SystemTime) -> u32 {
    match SystemTime::now().duration_since(time) {
        Ok(elapsed) => (elapsed.as_secs() / 86_400) as u32,
        Err(_) => 0,
    }
}

pub fn dir_age_in_days(path: &Path) -> Option<u32> {
    modified_at(path).map(age_in_days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sums_nested_file_sizes() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        let mut file = fs::File::create(dir.path().join("nested/data.bin")).unwrap();
        file.write_all(&vec![0u8; 4096]).unwrap();
        assert_eq!(dir_size(dir.path()), 4096);
    }

    #[test]
    fn reports_zero_for_missing_path() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(dir_size(&dir.path().join("nope")), 0);
    }

    #[test]
    fn indexed_helper_returns_consistent_sizes() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("tree");
        fs::create_dir_all(tree.join("nested")).unwrap();
        fs::write(tree.join("nested/a.bin"), vec![0u8; 8192]).unwrap();
        let index = crate::size_cache::SizeIndex::load(home.path());
        let (first, _) = dir_size_indexed(&index, &tree);
        let (second, reused) = dir_size_indexed(&index, &tree);
        assert_eq!(first, second);
        assert!(reused, "第二次应复用索引");
        assert!(first >= 8192);
    }

    #[test]
    fn indexed_helper_sees_new_files() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("tree");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("a.bin"), vec![0u8; 4096]).unwrap();
        let index = crate::size_cache::SizeIndex::load(home.path());
        let (before, _) = dir_size_indexed(&index, &tree);
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(tree.join("b.bin"), vec![0u8; 4096]).unwrap();
        let (after, reused) = dir_size_indexed(&index, &tree);
        assert!(!reused, "目录变化后不能复用");
        assert!(after > before);
    }

    #[test]
    fn indexed_helper_sees_in_place_rewrites() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("tree");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("a.bin"), vec![0u8; 4096]).unwrap();
        let index = crate::size_cache::SizeIndex::load(home.path());
        let (before, _) = dir_size_indexed(&index, &tree);
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(tree.join("a.bin"), vec![0u8; 65_536]).unwrap();
        let (after, reused) = dir_size_indexed(&index, &tree);
        assert!(!reused, "原地改写文件后不能复用");
        assert!(after > before, "size {before} -> {after}");
    }
}
