use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;
use walkdir::WalkDir;

/// Allocated size of a file or directory tree, always recomputed.
///
/// Callers that can tolerate a cached value should use [`dir_size_indexed`], which
/// honours `~/.cleanx/index.json`.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return if meta.is_file() || meta.file_type().is_symlink() {
            allocated_bytes(&meta)
        } else {
            0
        };
    }

    // Split near the root of a large cache or bundle. The same bounded
    // pool is used when an inventory is already walking several apps.
    let pool = crate::pool::rayon_pool();
    // Large bundles often concentrate their files several levels below
    // Contents. Keep those levels stealable on the existing bounded pool.
    let bundle = cfg!(target_os = "macos") && path.extension().is_some_and(|ext| ext == "app");
    let levels = if bundle { 7 } else { 4 };
    pool.install(|| measure_tree(path, levels, pool.current_num_threads(), bundle))
}

#[cfg(target_os = "macos")]
fn bulk_size(path: &Path, folders: Option<&mut Vec<std::path::PathBuf>>) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn cx_measure_tree(
            path: *const libc::c_char,
            total: *mut u64,
            names: *mut u8,
            capacity: usize,
        ) -> libc::c_int;
    }
    let root = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut bytes = 0;
    // Bound the entire name list by bytes. A second entry-count limit
    // would cause a redundant directory walk for many short names.
    let mut names = folders.as_ref().map(|_| vec![0u8; 16384]);
    let (ptr, len) = names.as_mut().map_or((std::ptr::null_mut(), 0), |buf| {
        (buf.as_mut_ptr(), buf.len())
    });
    // SAFETY: all buffers live until the synchronous call returns. A null
    // name buffer requests recursive measurement, otherwise writes are
    // bounded by len. Only consume names after a complete, successful read.
    let used = unsafe { cx_measure_tree(root.as_ptr(), &mut bytes, ptr, len) };
    let used = usize::try_from(used).ok()?;
    if let (Some(names), Some(folders)) = (names, folders) {
        let names = names.get(..used)?;
        folders.extend(
            names
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|name| path.join(std::ffi::OsStr::from_bytes(name))),
        );
    }
    Some(bytes)
}

fn measure_tree(path: &Path, levels: u8, budget: usize, bundle: bool) -> u64 {
    use rayon::prelude::*;
    let split = levels > 0 && (budget > 1 || bundle);
    let mut folders = Vec::new();
    #[cfg(target_os = "macos")]
    let measured = bulk_size(path, split.then_some(&mut folders));
    #[cfg(not(target_os = "macos"))]
    let measured: Option<u64> = None;
    let bytes = measured.unwrap_or_else(|| walk_size(path, split, &mut folders));
    if folders.is_empty() {
        return bytes;
    }
    let per_folder = budget.div_ceil(folders.len());
    bytes
        + folders
            .par_iter()
            .map(|p| measure_tree(p, levels - 1, per_folder, bundle))
            .sum::<u64>()
}

// Conventional reader for unsupported, incomplete or high-fanout batches.
fn walk_size(path: &Path, split: bool, folders: &mut Vec<std::path::PathBuf>) -> u64 {
    use rayon::prelude::*;
    let mut bytes = 0;
    let mut walk = WalkDir::new(path)
        .follow_links(false)
        .follow_root_links(false)
        .min_depth(1);
    if split {
        walk = walk.max_depth(1);
    }
    for entry in walk.into_iter().flatten() {
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                bytes += allocated_bytes(&meta);
            }
        } else if split && entry.file_type().is_dir() {
            folders.push(entry.into_path());
            // Keep the staging list bounded even in package stores with
            // hundreds of thousands of children.
            if folders.len() == 256 {
                bytes += folders
                    .par_iter()
                    .map(|p| measure_tree(p, 0, 1, false))
                    .sum::<u64>();
                folders.clear();
            }
        }
    }
    bytes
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
        blocks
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
