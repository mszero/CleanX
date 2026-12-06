use jwalk::WalkDir;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let meta = fs::symlink_metadata(path);
    if let Ok(meta) = meta {
        if meta.file_type().is_file() || meta.file_type().is_symlink() {
            return meta.len();
        }
    }
    WalkDir::new(path)
        .skip_hidden(false)
        .follow_links(false)
        .parallelism(jwalk::Parallelism::RayonNewPool(0))
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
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
}
