use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Safe,
    Review,
}

impl RiskLevel {
    pub fn is_safe(self) -> bool {
        matches!(self, RiskLevel::Safe)
    }

    pub fn label(self) -> &'static str {
        match self {
            RiskLevel::Safe => "safe",
            RiskLevel::Review => "review",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    DevTools,
    Ai,
    Projects,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::DevTools => "dev_tools",
            Category::Ai => "ai",
            Category::Projects => "projects",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    All,
    Global,
    Projects,
}

impl Scope {
    pub fn parse(raw: &str) -> Option<Scope> {
        match raw {
            "all" => Some(Scope::All),
            "global" => Some(Scope::Global),
            "projects" | "purge" => Some(Scope::Projects),
            _ => None,
        }
    }

    pub fn includes_global(self) -> bool {
        matches!(self, Scope::All | Scope::Global)
    }

    pub fn includes_projects(self) -> bool {
        matches!(self, Scope::All | Scope::Projects)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanableItem {
    pub id: String,
    pub rule_id: String,
    pub name: String,
    pub category: Category,
    pub path: String,
    pub size_bytes: u64,
    pub size_mb: f64,
    pub risk_level: RiskLevel,
    pub vendor: Option<String>,
    pub description: String,
    pub rebuild_hint: String,
    pub estimated_seconds: u64,
    pub age_days: Option<u32>,
    pub default_selected: bool,
    pub ecosystem: Option<String>,
    /// For workspace copies: whether the copy holds work the parent lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_state: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanAccess {
    pub checked: usize,
    pub denied: Vec<String>,
    pub unknown: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    #[serde(default)]
    pub access: ScanAccess,
    pub session_id: String,
    pub scanned_at: String,
    pub scope: Scope,
    pub roots: Vec<String>,
    pub items: Vec<CleanableItem>,
    pub total_bytes: u64,
    pub total_mb: f64,
    pub global_bytes: u64,
    pub project_bytes: u64,
    pub default_selected_bytes: u64,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
    /// Session this scan was compared against, when one was available.
    #[serde(default)]
    pub previous: Option<String>,
}

impl ScanReport {
    pub fn empty(scope: Scope) -> Self {
        ScanReport {
            access: ScanAccess::default(),
            session_id: String::new(),
            scanned_at: String::new(),
            scope,
            roots: Vec::new(),
            items: Vec::new(),
            total_bytes: 0,
            total_mb: 0.0,
            global_bytes: 0,
            project_bytes: 0,
            default_selected_bytes: 0,
            skipped: Vec::new(),
            warnings: Vec::new(),
            previous: None,
        }
    }

    pub fn finalize(&mut self) {
        self.items
            .sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
        self.global_bytes = 0;
        self.project_bytes = 0;
        self.default_selected_bytes = 0;
        for item in &self.items {
            if item.category == Category::Projects {
                self.project_bytes += item.size_bytes;
            } else {
                self.global_bytes += item.size_bytes;
            }
            if item.default_selected {
                self.default_selected_bytes += item.size_bytes;
            }
        }
        self.total_bytes = self.global_bytes + self.project_bytes;
        self.total_mb = bytes_to_mb(self.total_bytes);
    }
}

pub fn bytes_to_mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashResult {
    pub moved: Vec<MovedItem>,
    pub failed: Vec<FailedItem>,
    /// Bytes that left their original location. Items are in the Trash, not freed.
    pub reclaimed_bytes: u64,
    pub reclaimed_mb: f64,
    /// Bytes the volume is expected to report as free once the Trash is emptied.
    #[serde(default)]
    pub trash_bytes: u64,
    #[serde(default)]
    pub trash_mb: f64,
    pub source: String,
    pub session_id: String,
    pub undo_hint: String,
    #[serde(default)]
    pub audit_broken: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovedItem {
    pub id: String,
    pub path: String,
    pub size_bytes: u64,
    pub rule_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailedItem {
    pub id: String,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: String,
    pub source: String,
    pub action: String,
    pub target_path: String,
    pub rule_id: String,
    pub reclaimed_bytes: u64,
    pub session_id: String,
    #[serde(default = "default_phase")]
    pub phase: String,
    #[serde(default)]
    pub operation_id: String,
}

fn default_phase() -> String {
    "SUCCESS".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupAction {
    pub master_path: String,
    pub target_path: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub shared_master: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DedupRecoveryStatus {
    Restored,
    ManualRestore,
    BackupRetained,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupRecovery {
    pub target_path: String,
    pub backup_path: String,
    pub status: DedupRecoveryStatus,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupReport {
    pub dry_run: bool,
    pub scanned_files: u64,
    pub candidate_groups: u64,
    pub duplicate_files: u64,
    pub reclaimed_bytes: u64,
    pub reclaimed_mb: f64,
    pub actions: Vec<DedupAction>,
    #[serde(default)]
    pub recovery: Vec<DedupRecovery>,
    pub failed: Vec<FailedItem>,
    #[serde(default)]
    pub reference_bytes: u64,
    #[serde(default)]
    pub reference_mb: f64,
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl DedupReport {
    pub fn empty(dry_run: bool) -> Self {
        DedupReport {
            dry_run,
            scanned_files: 0,
            candidate_groups: 0,
            duplicate_files: 0,
            reclaimed_bytes: 0,
            reclaimed_mb: 0.0,
            actions: Vec::new(),
            recovery: Vec::new(),
            failed: Vec::new(),
            reference_bytes: 0,
            reference_mb: 0.0,
            warnings: Vec::new(),
        }
    }

    pub fn finalize(&mut self) {
        self.duplicate_files = self.actions.len() as u64;
        let logical: u64 = self.actions.iter().map(|action| action.size_bytes).sum();
        self.reference_bytes = logical;
        self.reference_mb = bytes_to_mb(logical);
        self.reclaimed_bytes = if self.dry_run {
            0
        } else {
            self.actions
                .iter()
                .filter(|action| action.backup_path.is_none())
                .map(|action| action.size_bytes)
                .sum()
        };
        self.reclaimed_mb = bytes_to_mb(self.reclaimed_bytes);
        if !self.actions.is_empty() {
            self.warnings.push(
                "克隆文件与基准文件共享 APFS 数据块，释放空间按磁盘实际可用空间为准".to_string(),
            );
        }
    }
}
