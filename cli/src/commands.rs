use anyhow::{Context, Result};

use cleanx_core::{
    audit, human_size, move_to_trash, move_to_trash_in, paths, run_full_scan, Category, Ruleset,
    ScanReport, Scope, Settings, TrashResult,
};

use crate::args::SettingsAction;

pub fn scan(scope: cleanx_core::Scope, roots: &[std::path::PathBuf]) -> Result<ScanReport> {
    run_full_scan(scope, roots)
}

pub fn trash(session_id: &str, ids: &[String]) -> Result<TrashResult> {
    move_to_trash(session_id, ids, "CLI")
}

pub fn dedup(
    dirs: &[std::path::PathBuf],
    apply: bool,
    min_mb: u64,
) -> Result<cleanx_core::DedupReport> {
    let min_bytes = min_mb.saturating_mul(1_048_576).max(1);
    cleanx_core::deduplicate_models_apfs_with_threshold(dirs, !apply, "CLI", min_bytes)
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
        cleanx_core::Category::Projects,
        cleanx_core::Category::DevTools,
        cleanx_core::Category::Ai,
    ] {
        let items: Vec<&cleanx_core::CleanableItem> = report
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
        "\n会话 ID: {}\n执行清理: cleanx trash --session {} --ids <项目ID>\n",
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

pub fn format_dedup(report: &cleanx_core::DedupReport) -> String {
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

pub fn audit_entries(limit: usize) -> Result<Vec<cleanx_core::AuditEntry>> {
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

pub fn settings_summary(settings: &Settings) -> String {
    let mut out = String::from("自动清理策略:\n");
    out.push_str(&format!("  引擎版本: {}\n", env!("CARGO_PKG_VERSION")));
    for line in settings.description() {
        out.push_str(&format!("  {line}\n"));
    }
    out.push_str(&format!(
        "\n自动清理模型厂商: {}\n自定义项目目录: {}\n设置文件: ~/.cleanx/settings.json\n",
        if settings.vendors.is_empty() {
            "无".to_string()
        } else {
            settings.vendors.join(", ")
        },
        if settings.scan_roots.is_empty() {
            "未设置".to_string()
        } else {
            settings.scan_roots.join(", ")
        }
    ));
    out
}

fn parse_category(raw: &str) -> Result<Category> {
    match raw {
        "dev" | "dev_tools" | "devtools" => Ok(Category::DevTools),
        "ai" => Ok(Category::Ai),
        "projects" | "project" => Ok(Category::Projects),
        other => anyhow::bail!("未知分类 {other}，仅支持 dev / ai / projects"),
    }
}

pub fn settings_show() -> Result<Settings> {
    let home = paths::home_dir()?;
    Settings::load(&home)
}

pub fn settings_apply(action: &SettingsAction) -> Result<Settings> {
    let home = paths::home_dir()?;
    let mut settings = Settings::load(&home)?;
    match action {
        SettingsAction::Show => {}
        SettingsAction::Reset => settings = Settings::default(),
        SettingsAction::Vendor { vendor, enabled } => {
            settings.set_vendor_enabled(vendor, *enabled);
        }
        SettingsAction::Roots { add, remove } => {
            if let Some(add) = add {
                let normalized = crate::commands::normalize_root(add)?;
                if !settings.scan_roots.contains(&normalized) {
                    settings.scan_roots.push(normalized);
                }
            }
            if let Some(remove) = remove {
                let target = remove.display().to_string();
                settings.scan_roots.retain(|root| root != &target);
            }
        }
        SettingsAction::Set {
            category,
            mode,
            threshold,
            unit,
            min_mb,
        } => {
            let category = parse_category(category)?;
            let policy = settings.policy_mut(category);
            if let Some(mode) = mode {
                policy.mode = match mode.as_str() {
                    "off" | "关闭" => cleanx_core::CleanMode::Off,
                    "notify" | "提醒" => cleanx_core::CleanMode::Notify,
                    "auto" | "自动" => cleanx_core::CleanMode::Auto,
                    other => anyhow::bail!("未知模式 {other}，仅支持 off / notify / auto"),
                };
            }
            if let Some(value) = threshold {
                policy.threshold_value = *value;
            }
            if let Some(unit) = unit {
                policy.threshold_unit = match unit.as_str() {
                    "days" | "天" => cleanx_core::ThresholdUnit::Days,
                    "months" | "月" => cleanx_core::ThresholdUnit::Months,
                    other => anyhow::bail!("未知单位 {other}，仅支持 days / months"),
                };
            }
            if let Some(value) = min_mb {
                policy.min_size_mb = *value;
            }
        }
    }
    settings.save(&home)?;
    Ok(settings)
}

pub fn normalize_root(path: &std::path::Path) -> Result<String> {
    let home = paths::home_dir()?;
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    if !absolute.exists() {
        anyhow::bail!("目录不存在: {}", absolute.display());
    }
    let display = absolute.display().to_string();
    let home_text = home.display().to_string();
    Ok(if let Some(rest) = display.strip_prefix(&home_text) {
        format!("~{rest}")
    } else {
        display
    })
}

pub fn autoclean(
    dry_run: bool,
    extra_roots: &[std::path::PathBuf],
) -> Result<(ScanReport, Option<TrashResult>)> {
    let home = paths::home_dir()?;
    let settings = Settings::load(&home)?;
    let roots: Vec<std::path::PathBuf> = settings
        .scan_roots
        .iter()
        .map(std::path::PathBuf::from)
        .chain(extra_roots.iter().cloned())
        .collect();
    let mut report = run_full_scan(Scope::All, &roots)?;
    let ids = cleanx_core::settings::auto_trash(&settings, &report.items);
    if dry_run || ids.is_empty() {
        return Ok((report, None));
    }
    let result = move_to_trash_in(&home, &report.session_id, &ids, "AUTO")?;
    report.items.retain(|item| !ids.contains(&item.id));
    report.finalize();
    Ok((report, Some(result)))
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
