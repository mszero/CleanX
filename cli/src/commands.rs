use anyhow::{Context, Result};

use cleaner_core::{
    audit, human_size, move_to_trash, paths, run_full_scan, Ruleset, ScanReport, TrashResult,
};

pub fn scan(scope: cleaner_core::Scope, roots: &[std::path::PathBuf]) -> Result<ScanReport> {
    run_full_scan(scope, roots)
}

pub fn trash(session_id: &str, ids: &[String]) -> Result<TrashResult> {
    move_to_trash(session_id, ids, "CLI")
}

pub fn dedup(
    dirs: &[std::path::PathBuf],
    apply: bool,
    min_mb: u64,
) -> Result<cleaner_core::DedupReport> {
    let min_bytes = min_mb.saturating_mul(1_048_576).max(1);
    cleaner_core::deduplicate_models_apfs_with_threshold(dirs, !apply, "CLI", min_bytes)
}

pub fn format_scan(report: &ScanReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "扫描完成：共 {} 项，合计 {}（默认勾选 {}）\n",
        report.items.len(),
        human_size(report.total_bytes),
        human_size(report.default_selected_bytes)
    ));
    out.push_str(&format!(
        "开发缓存 {} · 陈旧项目 {}\n",
        human_size(report.global_bytes),
        human_size(report.project_bytes)
    ));
    for group in [
        cleaner_core::Category::Projects,
        cleaner_core::Category::DevTools,
        cleaner_core::Category::Ai,
    ] {
        let items: Vec<&cleaner_core::CleanableItem> = report
            .items
            .iter()
            .filter(|item| item.category == group)
            .collect();
        if items.is_empty() {
            continue;
        }
        let group_bytes: u64 = items.iter().map(|item| item.size_bytes).sum();
        out.push_str(&format!(
            "\n[{}] {}\n",
            group.label(),
            human_size(group_bytes)
        ));
        for item in items {
            let age = item
                .age_days
                .map(|days| format!("{days} 天未动"))
                .unwrap_or_else(|| "最近使用".to_string());
            out.push_str(&format!(
                "  {:>10}  {:<6}  {}\n      {}（{}, {}）\n",
                human_size(item.size_bytes),
                item.risk_level.label(),
                item.path,
                item.rebuild_hint,
                age,
                item.id
            ));
        }
    }
    for warning in &report.warnings {
        out.push_str(&format!("\n提示: {warning}\n"));
    }
    out.push_str(&format!(
        "\n会话 ID: {}\n执行清理: cleaner-cli trash --session {} --ids <项目ID>\n",
        report.session_id, report.session_id
    ));
    out
}

pub fn format_trash(result: &TrashResult) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "已移入废纸篓 {} 项，释放 {}\n",
        result.moved.len(),
        human_size(result.reclaimed_bytes)
    ));
    for item in &result.moved {
        out.push_str(&format!("  {}\n", item.path));
    }
    for item in &result.failed {
        out.push_str(&format!(
            "  跳过 {}: {}\n",
            if item.path.is_empty() {
                &item.id
            } else {
                &item.path
            },
            item.reason
        ));
    }
    out.push_str(&format!("\n{}\n", result.undo_hint));
    out
}

pub fn format_dedup(report: &cleaner_core::DedupReport) -> String {
    let mut out = String::new();
    let mode = if report.dry_run {
        "预览"
    } else {
        "已执行"
    };
    out.push_str(&format!(
        "{}：扫描 {} 个模型文件，发现 {} 组疑似重复，释放 {}\n",
        mode,
        report.scanned_files,
        report.candidate_groups,
        human_size(report.reclaimed_bytes)
    ));
    for action in report.actions.iter().take(50) {
        out.push_str(&format!(
            "  {} -> {}\n",
            action.target_path, action.master_path
        ));
    }
    for failed in &report.failed {
        out.push_str(&format!("  失败 {}: {}\n", failed.path, failed.reason));
    }
    if report.dry_run && !report.actions.is_empty() {
        out.push_str("\n使用 --apply 执行无损合并。\n");
    }
    out
}

pub fn audit_entries(limit: usize) -> Result<Vec<cleaner_core::AuditEntry>> {
    let home = paths::home_dir()?;
    audit::read_audit(&home, limit)
}

pub fn print_audit(limit: usize) -> Result<String> {
    let entries = audit_entries(limit)?;
    if entries.is_empty() {
        return Ok("暂无审计记录\n".to_string());
    }
    let mut out = String::new();
    for entry in entries {
        out.push_str(&format!(
            "{} [{}] {} {} {}\n",
            entry.timestamp,
            entry.source,
            entry.action,
            entry.target_path,
            human_size(entry.reclaimed_bytes)
        ));
    }
    Ok(out)
}

pub fn print_rules() -> Result<String> {
    let ruleset = Ruleset::embedded().context("内置规则表损坏")?;
    let mut out = format!(
        "规则版本 {}，共 {} 条\n\n",
        ruleset.version,
        ruleset.rules.len()
    );
    for rule in &ruleset.rules {
        out.push_str(&format!(
            "- {} [{}] {}：{}\n",
            rule.id,
            rule.risk_level.label(),
            rule.name,
            rule.description
        ));
    }
    out.push_str("\n项目清理目标:\n");
    for target in &ruleset.project_purge_rules.targets {
        out.push_str(&format!(
            "  {} ({}) 需 {}，超过 {} 天未更新\n",
            target.dir_name,
            target.ecosystem,
            target.marker_file,
            ruleset.project_purge_rules.stale_threshold_days
        ));
    }
    Ok(out)
}

pub fn doctor() -> Result<String> {
    let home = paths::home_dir()?;
    let mut out = String::new();
    out.push_str(&format!("主目录: {}\n", home.display()));
    out.push_str(&format!(
        "状态目录: {}\n",
        audit::state_dir(&home).display()
    ));
    let writable = std::fs::create_dir_all(audit::state_dir(&home)).is_ok();
    out.push_str(&format!(
        "审计目录可写: {}\n",
        if writable { "是" } else { "否" }
    ));
    out.push_str(&format!(
        "完全磁盘访问权限: {}\n",
        if full_disk_access(&home) {
            "已授权"
        } else {
            "未授权，部分目录将被跳过"
        }
    ));
    match Ruleset::embedded() {
        Ok(ruleset) => out.push_str(&format!(
            "内置规则: 正常（{} 条，{} 个项目目标）\n",
            ruleset.rules.len(),
            ruleset.project_purge_rules.targets.len()
        )),
        Err(error) => out.push_str(&format!("内置规则: 损坏 ({error})\n")),
    }
    Ok(out)
}

pub fn full_disk_access(home: &std::path::Path) -> bool {
    let probes = [
        home.join("Library/Safari"),
        home.join("Library/Mail"),
        std::path::PathBuf::from("/Library/Application Support/com.apple.TCC"),
    ];
    probes.iter().any(|path| std::fs::read_dir(path).is_ok())
}
