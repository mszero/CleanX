use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::audit::{state_dir, write_json_atomic};
use crate::model::{bytes_to_mb, Category, CleanableItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanMode {
    Off,
    Notify,
    Auto,
}

impl CleanMode {
    pub fn label(self) -> &'static str {
        match self {
            CleanMode::Off => "off",
            CleanMode::Notify => "notify",
            CleanMode::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdUnit {
    Days,
    Months,
}

impl ThresholdUnit {
    pub fn days(self, value: u32) -> u32 {
        match self {
            ThresholdUnit::Days => value,
            ThresholdUnit::Months => value.saturating_mul(30),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThresholdUnit::Days => "天",
            ThresholdUnit::Months => "个月",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryPolicy {
    pub mode: CleanMode,
    pub threshold_value: u32,
    pub threshold_unit: ThresholdUnit,
    pub min_size_mb: u64,
}

impl Default for CategoryPolicy {
    fn default() -> Self {
        CategoryPolicy {
            mode: CleanMode::Off,
            threshold_value: 14,
            threshold_unit: ThresholdUnit::Days,
            min_size_mb: 100,
        }
    }
}

impl CategoryPolicy {
    pub fn threshold_days(&self) -> u32 {
        self.threshold_value
            .max(1)
            .saturating_mul(match self.threshold_unit {
                ThresholdUnit::Days => 1,
                ThresholdUnit::Months => 30,
            })
    }

    pub fn is_active(&self) -> bool {
        self.mode != CleanMode::Off
    }

    pub fn accepts(&self, item: &CleanableItem) -> bool {
        if !item.risk_level.is_safe() {
            return false;
        }
        if item.size_bytes < self.min_size_mb.saturating_mul(1_048_576) {
            return false;
        }
        match item.age_days {
            Some(days) => days >= self.threshold_days(),
            None => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    pub scan_roots: Vec<String>,
    pub dev_tools: CategoryPolicy,
    pub ai: CategoryPolicy,
    pub projects: CategoryPolicy,
    #[serde(default = "default_vendors")]
    pub vendors: Vec<String>,
    /// Off by default. Cleanup outside the home directory removes files on someone
    /// else's disk, so it must be enabled deliberately.
    #[serde(default)]
    pub allow_removable_volumes: bool,
}

/// Vendors that own a local model store CleanX knows how to reclaim.
pub const KNOWN_VENDORS: [&str; 2] = ["ollama", "hugging_face"];

fn default_vendors() -> Vec<String> {
    KNOWN_VENDORS
        .iter()
        .map(|vendor| vendor.to_string())
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            scan_roots: Vec::new(),
            dev_tools: CategoryPolicy {
                threshold_value: 14,
                min_size_mb: 100,
                ..CategoryPolicy::default()
            },
            ai: CategoryPolicy {
                threshold_value: 30,
                min_size_mb: 200,
                ..CategoryPolicy::default()
            },
            projects: CategoryPolicy {
                threshold_value: 14,
                min_size_mb: 100,
                ..CategoryPolicy::default()
            },
            vendors: default_vendors(),
            allow_removable_volumes: false,
        }
    }
}

impl Settings {
    pub fn path(home: &Path) -> std::path::PathBuf {
        state_dir(home).join("settings.json")
    }

    pub fn load(home: &Path) -> Result<Self> {
        let path = Self::path(home);
        if !path.exists() {
            return Ok(Settings::default());
        }
        let raw =
            std::fs::read(&path).with_context(|| format!("无法读取设置 {}", path.display()))?;
        let settings: Settings = serde_json::from_slice(&raw)
            .with_context(|| format!("设置文件损坏，已停止自动清理: {}", path.display()))?;
        Ok(settings.normalized())
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        std::fs::create_dir_all(state_dir(home))?;
        write_json_atomic(&Self::path(home), &self.clone().normalized())
    }

    /// Applies `change` to the current on-disk settings under an exclusive lock.
    ///
    /// Two processes calling `save` concurrently both read the same file and the
    /// later write wins, silently discarding the other's change. Callers that read
    /// modify and write must go through here instead.
    pub fn update<F>(home: &Path, change: F) -> Result<Self>
    where
        F: FnOnce(&mut Settings) -> Result<()>,
    {
        std::fs::create_dir_all(state_dir(home))?;
        let _guard = crate::audit::exclusive_lock(&state_dir(home).join("settings.lock"))?;
        let mut settings = Settings::load(home)?;
        change(&mut settings)?;
        settings.save(home)?;
        Ok(settings)
    }

    fn normalized(mut self) -> Self {
        self.version = 1;
        for policy in [&mut self.dev_tools, &mut self.ai, &mut self.projects] {
            policy.threshold_value = policy.threshold_value.max(1);
            policy.min_size_mb = policy.min_size_mb.min(100_000);
        }
        self.scan_roots.retain(|root| !root.trim().is_empty());
        self
    }

    pub fn enables_vendor(&self, vendor: &str) -> bool {
        let lower = vendor.to_ascii_lowercase();
        self.vendors.iter().any(|value| value == &lower)
    }

    /// Enables or disables a model vendor.
    ///
    /// Unknown names are rejected: accepting them would put an entry in the settings
    /// file that no rule can ever match, which looks configured but does nothing.
    pub fn set_vendor_enabled(&mut self, vendor: &str, enabled: bool) -> anyhow::Result<()> {
        let lower = vendor.to_ascii_lowercase();
        if !KNOWN_VENDORS.contains(&lower.as_str()) {
            anyhow::bail!(
                "未知模型厂商: {vendor}（支持: {}）",
                KNOWN_VENDORS.join(", ")
            );
        }
        if enabled {
            if !self.vendors.contains(&lower) {
                self.vendors.push(lower);
            }
        } else {
            self.vendors.retain(|value| value != &lower);
        }
        Ok(())
    }

    pub fn policy(&self, category: Category) -> &CategoryPolicy {
        match category {
            Category::DevTools => &self.dev_tools,
            Category::Ai => &self.ai,
            Category::Projects => &self.projects,
        }
    }

    pub fn policy_mut(&mut self, category: Category) -> &mut CategoryPolicy {
        match category {
            Category::DevTools => &mut self.dev_tools,
            Category::Ai => &mut self.ai,
            Category::Projects => &mut self.projects,
        }
    }

    pub fn auto_enabled(&self) -> bool {
        [&self.dev_tools, &self.ai, &self.projects]
            .iter()
            .any(|policy| policy.mode == CleanMode::Auto)
    }

    pub fn matching_items<'a>(
        &'a self,
        items: &'a [CleanableItem],
        auto_only: bool,
    ) -> impl Iterator<Item = &'a CleanableItem> {
        items
            .iter()
            .filter(move |item| self.accepts(item, auto_only))
    }

    pub fn matching_ids(&self, items: &[CleanableItem], auto_only: bool) -> Vec<String> {
        self.matching_items(items, auto_only)
            .map(|item| item.id.clone())
            .collect()
    }

    fn accepts(&self, item: &CleanableItem, auto_only: bool) -> bool {
        let policy = self.policy(item.category);
        if auto_only && policy.mode != CleanMode::Auto {
            return false;
        }
        if item.category == Category::Ai
            && item
                .vendor
                .as_deref()
                .map(|vendor| !self.enables_vendor(vendor))
                .unwrap_or(false)
        {
            return false;
        }
        policy.accepts(item)
    }

    pub fn matching_bytes(&self, items: &[CleanableItem], auto_only: bool) -> u64 {
        self.matching_items(items, auto_only)
            .map(|item| item.size_bytes)
            .sum()
    }

    pub fn vendor_enabled_count(&self) -> usize {
        self.vendors.len()
    }

    pub fn description(&self) -> Vec<String> {
        let rows = [
            (Category::DevTools, &self.dev_tools),
            (Category::Ai, &self.ai),
            (Category::Projects, &self.projects),
        ];
        rows.iter()
            .map(|(category, policy)| {
                format!(
                    "{}：{}，阈值 {} {}，≥ {} MB",
                    category.label(),
                    match policy.mode {
                        CleanMode::Off => "关闭",
                        CleanMode::Notify => "仅提醒",
                        CleanMode::Auto => "自动清理",
                    },
                    policy.threshold_value,
                    policy.threshold_unit.label(),
                    policy.min_size_mb
                )
            })
            .collect()
    }
}

pub fn apply_to_report(settings: &Settings, report: &mut crate::model::ScanReport) {
    for item in &mut report.items {
        let policy = settings.policy(item.category);
        if policy.mode != CleanMode::Off && settings.accepts(item, false) {
            item.default_selected = true;
        }
    }
    report.finalize();
}

pub fn auto_trash(settings: &Settings, items: &[CleanableItem]) -> Vec<String> {
    settings.matching_ids(items, true)
}

pub fn summary_line(settings: &Settings, items: &[CleanableItem]) -> String {
    let (count, bytes) = settings
        .matching_items(items, true)
        .fold((0usize, 0u64), |(count, bytes), item| {
            (count + 1, bytes + item.size_bytes)
        });
    format!(
        "自动清理候选 {} 项，合计 {:.1} MB",
        count,
        bytes_to_mb(bytes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RiskLevel;

    fn item(category: Category, age: u32, mb: u64) -> CleanableItem {
        CleanableItem {
            id: "x".into(),
            rule_id: "rule".into(),
            name: "x".into(),
            category,
            path: "/tmp/x".into(),
            size_bytes: mb * 1_048_576,
            size_mb: mb as f64,
            risk_level: RiskLevel::Safe,
            vendor: None,
            description: String::new(),
            rebuild_hint: String::new(),
            estimated_seconds: 0,
            age_days: Some(age),
            default_selected: true,
            ecosystem: None,
            copy_state: None,
        }
    }

    #[test]
    fn auto_policy_respects_threshold_and_size() {
        let mut settings = Settings::default();
        settings.dev_tools.mode = CleanMode::Auto;
        settings.dev_tools.threshold_value = 10;
        settings.dev_tools.min_size_mb = 50;
        let items = vec![
            item(Category::DevTools, 12, 80),
            item(Category::DevTools, 5, 80),
        ];
        assert_eq!(settings.matching_ids(&items, true).len(), 1);
    }

    #[test]
    fn review_items_are_never_auto() {
        let mut settings = Settings::default();
        settings.ai.mode = CleanMode::Auto;
        let mut risky = item(Category::Ai, 90, 500);
        risky.risk_level = RiskLevel::Review;
        assert!(settings.matching_ids(&[risky], true).is_empty());
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        settings.ai.mode = CleanMode::Auto;
        settings.ai.threshold_unit = ThresholdUnit::Months;
        settings.ai.threshold_value = 2;
        settings.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path()).unwrap();
        assert_eq!(loaded.ai.mode, CleanMode::Auto);
        assert_eq!(loaded.ai.threshold_days(), 60);
    }
}

#[cfg(test)]
mod concurrency {
    use super::*;

    #[test]
    fn update_does_not_discard_other_categories() {
        let home = tempfile::tempdir().unwrap();
        Settings::default().save(home.path()).unwrap();

        // Mirrors what two processes editing different categories must produce.
        Settings::update(home.path(), |s| {
            s.dev_tools.mode = CleanMode::Auto;
            s.dev_tools.threshold_value = 11;
            Ok(())
        })
        .unwrap();
        Settings::update(home.path(), |s| {
            s.ai.mode = CleanMode::Auto;
            s.ai.threshold_value = 22;
            Ok(())
        })
        .unwrap();

        let final_state = Settings::load(home.path()).unwrap();
        assert_eq!(final_state.dev_tools.mode, CleanMode::Auto);
        assert_eq!(final_state.dev_tools.threshold_value, 11);
        assert_eq!(final_state.ai.mode, CleanMode::Auto);
        assert_eq!(final_state.ai.threshold_value, 22);
    }

    #[test]
    fn a_failing_change_leaves_the_file_untouched() {
        let home = tempfile::tempdir().unwrap();
        Settings::default().save(home.path()).unwrap();
        let before = Settings::load(home.path()).unwrap();

        let result = Settings::update(home.path(), |s| {
            s.ai.threshold_value = 99;
            anyhow::bail!("拒绝写入")
        });
        assert!(result.is_err());
        let after = Settings::load(home.path()).unwrap();
        assert_eq!(after.ai.threshold_value, before.ai.threshold_value);
    }
}
