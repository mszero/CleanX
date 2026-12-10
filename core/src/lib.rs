pub mod approval;
pub mod apps;
pub mod audit;
pub mod browse;
pub mod dedup;
pub mod diff;
pub mod estimator;
pub mod model;
pub mod paths;
pub mod pool;
pub mod rules;
pub mod safe_fs;
pub mod safety;
pub mod scanner;
pub mod session;
pub mod settings;
pub mod size;
pub mod size_cache;
pub mod storage;
pub mod trash_ops;
pub mod watch;
pub mod workspace;

pub use dedup::{deduplicate_models_apfs, deduplicate_models_apfs_with_threshold, MIN_MODEL_BYTES};
pub use estimator::{
    estimate_ecosystem_rebuild, estimate_rule_rebuild, human_size, RebuildEstimate,
};
pub use model::{
    AuditEntry, Category, CleanableItem, DedupAction, DedupReport, FailedItem, MovedItem,
    RiskLevel, ScanReport, Scope, TrashResult,
};
pub use rules::{Ruleset, RULES_JSON};
pub use safety::validate_target;
pub use scanner::{run_full_scan, run_scan};
pub use session::{now_rfc3339, ScanSession};
pub use settings::{apply_to_report, CategoryPolicy, CleanMode, Settings, ThresholdUnit};
pub use storage::{category_usage, overview, StorageOverview, UsageReport};
pub use trash_ops::{move_to_trash, move_to_trash_in, UNDO_HINT};
