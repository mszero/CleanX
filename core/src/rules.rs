use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::model::{Category, RiskLevel};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildrenSpec {
    pub min_age_days: u32,
    #[serde(default = "default_max_items")]
    pub max_items: usize,
}

fn default_max_items() -> usize {
    40
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub category: Category,
    pub name: String,
    #[serde(default)]
    pub vendor: Option<String>,
    pub paths: Vec<String>,
    pub risk_level: RiskLevel,
    pub default_selected: bool,
    pub rebuild_cost_hint: String,
    pub description: String,
    #[serde(default)]
    pub children: Option<ChildrenSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurgeTarget {
    pub dir_name: String,
    pub marker_file: String,
    pub ecosystem: String,
    pub risk_level: RiskLevel,
    /// Reported by scans but never selected automatically.
    ///
    /// A project-level `.local` can hold patches, SQL dumps and logs; surfacing it
    /// lets the user decide while keeping it out of any bulk action.
    #[serde(default)]
    pub manual_only: bool,
    #[serde(default)]
    pub note: Option<String>,
    /// Regex matched against the directory name instead of an exact comparison.
    ///
    /// Used for classes of directories that share a naming convention rather than a
    /// fixed name, such as tool-created workspace copies.
    #[serde(default)]
    pub pattern: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectPurgeRules {
    pub default_scan_roots: Vec<String>,
    pub stale_threshold_days: u32,
    pub targets: Vec<PurgeTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ruleset {
    pub version: String,
    pub rules: Vec<Rule>,
    pub project_purge_rules: ProjectPurgeRules,
}

pub const RULES_JSON: &str = include_str!("../rules/rules.json");

impl Ruleset {
    pub fn embedded() -> Result<Self> {
        Self::from_json(RULES_JSON)
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        let ruleset: Ruleset = serde_json::from_str(raw)?;
        ruleset.validate()?;
        Ok(ruleset)
    }

    pub fn validate(&self) -> Result<()> {
        if self.rules.is_empty() {
            bail!("规则表为空，已停止扫描");
        }
        for rule in &self.rules {
            if rule.id.trim().is_empty() {
                bail!("规则缺少 id，已停止扫描");
            }
            if rule.paths.is_empty() {
                bail!("规则 {} 缺少路径，已停止扫描", rule.id);
            }
        }
        if self.project_purge_rules.targets.is_empty() {
            bail!("规则表缺少项目清理目标，已停止扫描");
        }
        Ok(())
    }

    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    pub fn target(&self, dir_name: &str) -> Option<&PurgeTarget> {
        self.project_purge_rules
            .targets
            .iter()
            .find(|target| target.dir_name == dir_name)
    }

    /// Exact-name match first, then the regex patterns.
    pub fn match_target(&self, dir_name: &str) -> Option<&PurgeTarget> {
        if let Some(exact) = self.target(dir_name) {
            return Some(exact);
        }
        self.project_purge_rules
            .targets
            .iter()
            .filter_map(|target| target.pattern.as_deref().map(|pattern| (target, pattern)))
            .find_map(|(target, pattern)| {
                regex::Regex::new(pattern)
                    .ok()
                    .filter(|regex| regex.is_match(dir_name))
                    .map(|_| target)
            })
    }

    pub fn marker_files(&self) -> Vec<&str> {
        self.project_purge_rules
            .targets
            .iter()
            .map(|target| target.marker_file.as_str())
            .collect()
    }

    pub fn artifact_dirs(&self) -> Vec<&str> {
        self.project_purge_rules
            .targets
            .iter()
            .map(|target| target.dir_name.as_str())
            .collect()
    }

    pub fn model_paths(&self, home: &Path) -> Vec<PathBuf> {
        self.rules
            .iter()
            .filter(|rule| rule.category == Category::Ai)
            .flat_map(|rule| {
                rule.paths
                    .iter()
                    .filter_map(|raw| crate::paths::expand_home(raw, home).ok())
            })
            .collect()
    }

    pub fn rule_owns_path(&self, rule_id: &str, home: &Path, candidate: &Path) -> bool {
        let Some(rule) = self.rule(rule_id) else {
            return false;
        };
        rule.paths.iter().any(|raw| {
            crate::paths::expand_home(raw, home)
                .map(|path| {
                    let lexical = crate::paths::normalize_lexical(&path);
                    let candidate = crate::paths::normalize_lexical(candidate);
                    crate::paths::is_within(&candidate, &lexical)
                })
                .unwrap_or(false)
        })
    }
}
