use std::sync::{Arc, OnceLock};

/// Shared rayon pool used by every parallel directory walk.
///
/// Creating a pool per traversal costs thread spawns and lets concurrent callers
/// oversubscribe the disk; one bounded pool keeps I/O queue depth predictable.
pub fn rayon_pool() -> Arc<rayon::ThreadPool> {
    static POOL: OnceLock<Arc<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(4)
            .clamp(2, 8);
        Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .thread_name(|index| format!("cleanx-scan-{index}"))
                .build()
                .expect("无法创建扫描线程池"),
        )
    })
    .clone()
}

pub fn parallelism() -> jwalk::Parallelism {
    jwalk::Parallelism::RayonExistingPool {
        pool: rayon_pool(),
        busy_timeout: None,
    }
}
