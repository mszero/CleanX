use jwalk::WalkDir;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let meta = fs::symlink_metadata(path);
    if let Ok(meta) = meta {
        if meta.file_type().is_file() || meta.file_type().is_symlink() {
            return allocated_bytes(&meta);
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
        .map(|meta| allocated_bytes(&meta))
        .sum()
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
}
