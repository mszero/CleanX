use anyhow::{Context, Result};

use cleanx_core::{
    audit, human_size, move_to_trash, paths, run_full_scan, trash_ops::move_approved_to_trash,
    Category, Ruleset, ScanReport, Scope, Settings, TrashResult,
};

use crate::args::SettingsAction;

pub fn scan(scope: cleanx_core::Scope, roots: &[std::path::PathBuf]) -> Result<ScanReport> {
    let home = paths::home_dir()?;
    let mut effective: Vec<std::path::PathBuf> = roots.to_vec();
    if effective.is_empty() {
        if let Ok(settings) = Settings::load(&home) {
            effective.extend(settings.scan_roots.iter().map(std::path::PathBuf::from));
        }
    }
    // The bundled GUI opts in. stdout stays a single, backwards-compatible report.
    let progress = std::env::var("CLEANX_SCAN_PROGRESS").as_deref() == Ok("1");
    cleanx_core::scanner::scan_with_progress(
        &home,
        scope,
        &effective,
        None,
        if progress { Some(emit_progress) } else { None },
    )
}

fn emit_progress(snapshot: &cleanx_core::scanner::ScanProgress) {
    use std::io::Write;
    if let Ok(line) = serde_json::to_string(snapshot) {
        let _ = writeln!(std::io::stderr().lock(), "CLEANX_PROGRESS {line}");
    }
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
        "已移入废纸篓 {} 项，共 {}（清空废纸篓后才会真正释放）\n",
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
    let theoretical = if report.reference_bytes > 0 {
        report.reference_bytes
    } else {
        report.reclaimed_bytes
    };
    out.push_str(&format!(
        "{}：扫描 {} 个模型文件，发现 {} 组疑似重复，理论可省 {}\n",
        mode,
        report.scanned_files,
        report.candidate_groups,
        human_size(theoretical)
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
    for entry in &report.recovery {
        use cleanx_core::model::DedupRecoveryStatus::*;
        let status = match entry.status {
            Restored => "原文件已恢复",
            ManualRestore => "需要手动核验并恢复",
            BackupRetained => "合并成功，仍保留备份",
        };
        out.push_str(&format!(
            "  {status} {} (备份 {})\n",
            entry.target_path, entry.backup_path
        ));
        if let Some(detail) = &entry.detail {
            out.push_str(&format!("    {detail}\n"));
        }
    }
    for warning in &report.warnings {
        out.push_str(&format!("提示: {warning}\n"));
    }
    if !report.dry_run {
        out.push_str(&format!(
            "\n已执行合并 {} 个文件（克隆共享数据块，实际回收以系统可用空间为准）。\n",
            report.duplicate_files
        ));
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

pub fn usage_report(path: Option<&str>) -> Result<cleanx_core::UsageReport> {
    let home = paths::home_dir()?;
    match path {
        Some(raw) => {
            let target = if raw == "~" {
                home.clone()
            } else if let Some(rest) = raw.strip_prefix("~/") {
                home.join(rest)
            } else {
                std::path::PathBuf::from(raw)
            };
            cleanx_core::storage::category_usage_with_path(&home, Some(&target))
        }
        None => cleanx_core::storage::category_usage(&home),
    }
}

pub fn human_bytes(bytes: u64) -> String {
    human_size(bytes)
}

pub fn storage_overview() -> Result<cleanx_core::StorageOverview> {
    cleanx_core::storage::overview()
}

pub fn format_storage(overview: &cleanx_core::StorageOverview) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "物理容量 {} · 已用 {} · 可用 {} · 可用占 {:.1}%\n",
        human_size(overview.physical_bytes),
        human_size(overview.physical_bytes.saturating_sub(overview.free_bytes)),
        human_size(overview.free_bytes),
        if overview.physical_bytes > 0 {
            overview.free_bytes as f64 / overview.physical_bytes as f64 * 100.0
        } else {
            0.0
        }
    ));
    out.push_str(&format!(
        "系统 {} · 数据 {} · 应用 {}\n\n",
        human_size(overview.system_bytes),
        human_size(overview.data_bytes),
        human_size(overview.app_bytes)
    ));
    for disk in &overview.disks {
        out.push_str(&format!(
            "{}  {}，{} 个分区\n",
            disk.disk_id,
            human_size(disk.size_bytes),
            disk.partitions.len()
        ));
        for partition in &disk.partitions {
            out.push_str(&format!(
                "  {}  {:>10}  {}{}\n",
                partition.device_id,
                human_size(partition.size_bytes),
                partition.content,
                partition
                    .container_id
                    .as_ref()
                    .map(|id| format!(" -> {id}"))
                    .unwrap_or_default()
            ));
        }
    }
    out.push_str("\nAPFS 容器\n");
    for container in &overview.containers {
        out.push_str(&format!(
            "  {}  已用 {} / {}  可用 {}\n",
            container.container_id,
            human_size(container.used_bytes),
            human_size(container.capacity_bytes),
            human_size(container.free_bytes)
        ));
        for volume in &container.volumes {
            out.push_str(&format!(
                "    {:<16} {:>10}  {}\n",
                volume.name,
                human_size(volume.used_bytes),
                volume
                    .mount_point
                    .clone()
                    .unwrap_or_else(|| "未挂载".to_string())
            ));
        }
    }
    out
}

fn category_name(category: &str) -> &'static str {
    match category {
        "apps" => "应用",
        "user_files" => "个人文件",
        "library" => "资源库",
        "developer" => "开发者",
        _ => "其他",
    }
}

pub fn browse_path(path: Option<&str>) -> Result<cleanx_core::browse::BrowseReport> {
    let home = paths::home_dir()?;
    match path {
        Some(raw) => cleanx_core::browse::browse_home_path(&home, raw),
        None => cleanx_core::browse::browse_default(&home),
    }
}

pub fn format_browse(report: &cleanx_core::browse::BrowseReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("{}\n", report.path));
    if let Some(mount) = &report.mount_point {
        out.push_str(&format!("挂载点: {mount}\n"));
    }
    out.push_str(&format!(
        "总计 {} · 文件 {} · 目录 {} · 隐藏文件 {}\n\n",
        human_size(report.bytes),
        report.file_count,
        report.dir_count,
        report.hidden_file_count
    ));
    for entry in &report.entries {
        if entry.kind == "directory" {
            out.push_str(&format!(
                "  {:>10}  {:>8} 文件 {:>6} 目录  {}/{}\n",
                human_size(entry.bytes),
                entry.file_count,
                entry.dir_count,
                if entry.hidden { "·" } else { " " },
                entry.name
            ));
        } else {
            out.push_str(&format!(
                "  {:>10}  {:>8}       {:>6}      {}/{}\n",
                human_size(entry.bytes),
                "",
                "",
                if entry.hidden { "·" } else { " " },
                entry.name
            ));
        }
    }
    if report.truncated {
        out.push_str("\n（已截断，仅显示占用最大的 400 项）\n");
    }
    for note in &report.notes {
        out.push_str(&format!("提示: {note}\n"));
    }
    out
}

pub fn format_usage(report: &cleanx_core::UsageReport) -> String {
    let mut out = String::new();
    if report.root_kind == "directory" {
        out.push_str(&format!("{}\n", report.path));
        if let Some(mount) = &report.mount_point {
            out.push_str(&format!("挂载点: {mount}\n"));
        }
        out.push_str(&format!(
            "总计 {} · 文件 {} · 目录 {} · 隐藏文件 {}\n\n",
            human_size(report.total_bytes),
            report.file_count,
            report.dir_count,
            report.hidden_file_count
        ));
        for entry in report.entries.iter().take(40) {
            out.push_str(&format!(
                "  {:>10}  {}\n",
                human_size(entry.bytes),
                entry.path
            ));
        }
        for note in &report.notes {
            out.push_str(&format!("提示: {note}\n"));
        }
        return out;
    }
    out.push_str(&format!(
        "存储分析：可统计 {}（{} 分类）\n\n",
        human_size(report.total_bytes),
        report.categories.len()
    ));
    for category in &report.categories {
        out.push_str(&format!(
            "{}  {}\n",
            category_name(&category.category),
            human_size(category.bytes)
        ));
        for entry in category.top.iter().take(8) {
            out.push_str(&format!(
                "  {:>10}  {}\n",
                human_size(entry.bytes),
                entry.path
            ));
        }
    }
    for note in &report.notes {
        out.push_str(&format!("\n提示: {note}\n"));
    }
    out
}

pub fn apps_scan() -> Result<cleanx_core::apps::AppScanReport> {
    let home = paths::home_dir()?;
    cleanx_core::apps::scan_home(&home)
}

pub fn apps_uninstall(ids: &[String]) -> Result<cleanx_core::apps::RemovalReport> {
    let home = paths::home_dir()?;
    let session = cleanx_core::apps::scan_home(&home)?;
    cleanx_core::apps::remove_apps(&home, &session, ids, "CLI")
}

pub fn apps_forget(packages: &[String]) -> Result<cleanx_core::apps::RemovalReport> {
    let home = paths::home_dir()?;
    cleanx_core::apps::forget_packages(packages, &home, "CLI")
}

pub fn apps_toggle(id: &str, enabled: bool) -> Result<String> {
    let home = paths::home_dir()?;
    cleanx_core::apps::set_startup_enabled(&home, id, enabled, "CLI")
}

pub fn format_apps(report: &cleanx_core::apps::AppScanReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("已安装应用 {} 个\n\n", report.apps.len()));
    for app in &report.apps {
        let leftovers: u64 = app.leftovers.iter().map(|item| item.bytes).sum();
        out.push_str(&format!(
            "  {:>10}  {:<8} {:<34} {}{}{}\n",
            human_size(app.bytes),
            app.kind,
            truncate(&app.name, 34),
            app.version.clone().unwrap_or_default(),
            if leftovers > 0 {
                format!("  残留 {}", human_size(leftovers))
            } else {
                String::new()
            },
            if app.running { "  运行中" } else { "" }
        ));
        out.push_str(&format!("              {}  ({})\n", app.path, app.id));
    }
    out.push_str(&format!(
        "\n启动项 {} 个 · 后台服务 {} 个\n",
        report.startup_items.len(),
        report.background_items.len()
    ));
    for item in report
        .startup_items
        .iter()
        .chain(report.background_items.iter())
    {
        out.push_str(&format!(
            "  [{}] {:<10} {}  {}\n",
            if item.enabled { "启用" } else { "禁用" },
            item.kind,
            item.name,
            item.id
        ));
    }
    for note in &report.notes {
        out.push_str(&format!("\n提示: {note}\n"));
    }
    out
}

fn truncate(value: &str, limit: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= limit {
        return value.to_string();
    }
    chars[..limit.saturating_sub(1)].iter().collect::<String>() + "…"
}

pub fn settings_summary(settings: &Settings) -> String {
    let mut out = String::from("自动清理策略:\n");
    out.push_str(&format!("  引擎版本: {}\n", crate::cleanx_version()));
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
    // A read outside the lock is fine for a display-only action.
    if matches!(action, SettingsAction::Show) {
        return Settings::load(&home);
    }
    // Every mutating action goes through the locked read-modify-write: two processes
    // editing different categories must not discard each other's change.
    Settings::update(&home, |settings| {
        match action {
            SettingsAction::Show => {}
            SettingsAction::Reset => {
                *settings = Settings::default();
            }
            SettingsAction::Volumes { enabled } => {
                settings.allow_removable_volumes = *enabled;
            }
            SettingsAction::Vendor { vendor, enabled } => {
                settings.set_vendor_enabled(vendor, *enabled)?;
            }
            SettingsAction::Roots { add, remove } => {
                for add in add {
                    let normalized = crate::commands::normalize_root(add)?;
                    if !settings.scan_roots.contains(&normalized) {
                        settings.scan_roots.push(normalized);
                    }
                }
                for remove in remove {
                    let target = paths::expand_home(&remove.to_string_lossy(), &home).ok();
                    settings.scan_roots.retain(|root| {
                        std::path::Path::new(root) != remove
                            && !target.as_ref().is_some_and(|path| {
                                paths::expand_home(root, &home).as_ref().ok() == Some(path)
                            })
                    });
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
        Ok(())
    })
}

pub fn normalize_root(path: &std::path::Path) -> Result<String> {
    let home = paths::home_dir()?;
    let absolute = if path.starts_with("~") {
        paths::expand_home(&path.to_string_lossy(), &home)?
    } else if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    if !absolute.exists() {
        anyhow::bail!("目录不存在: {}", absolute.display());
    }
    if !absolute.is_dir() {
        anyhow::bail!("不是目录: {}", absolute.display());
    }
    let canonical = absolute.canonicalize()?;
    let home_canonical = home.canonicalize().unwrap_or_else(|_| home.clone());
    let sensitive = [
        home_canonical.join(".ssh"),
        home_canonical.join(".gnupg"),
        home_canonical.join("Library/Keychains"),
        home_canonical.join("Library/Messages"),
        home_canonical.join("Library/Mail"),
        home_canonical.join("Library/Safari"),
    ];
    if let Some(root) = sensitive
        .iter()
        .find(|root| canonical == **root || canonical.starts_with(root))
    {
        anyhow::bail!("拒绝把敏感目录添加为扫描根目录: {}", root.display());
    }
    Ok(match absolute.strip_prefix(&home) {
        Ok(relative) if relative.as_os_str().is_empty() => "~".to_string(),
        Ok(relative) => format!("~/{}", relative.display()),
        Err(_) => absolute.display().to_string(),
    })
}

pub struct AutoCleanOutcome {
    pub report: ScanReport,
    pub candidates: Vec<cleanx_core::model::CleanableItem>,
    pub result: Option<TrashResult>,
    pub preview_scope: String,
}

pub fn autoclean(
    dry_run: bool,
    extra_roots: &[std::path::PathBuf],
    expected_scope: Option<&str>,
) -> Result<AutoCleanOutcome> {
    let home = paths::home_dir()?;
    let settings = Settings::load(&home)?;
    let roots: Vec<std::path::PathBuf> = settings
        .scan_roots
        .iter()
        .map(std::path::PathBuf::from)
        .chain(extra_roots.iter().cloned())
        .collect();
    let mut report = run_full_scan(Scope::All, &roots)?;
    // The preview and approval must refer to the same ordered candidates.
    let (ids, candidates): (Vec<_>, Vec<_>) = settings
        .matching_items(&report.items, true)
        .map(|item| (item.id.clone(), item.clone()))
        .unzip();
    let session = cleanx_core::session::ScanSession::require(&home, Some(&report.session_id))?;
    let preview_scope = session.approval_scope(&ids)?;
    drop(session);
    if expected_scope.is_some_and(|scope| scope != preview_scope) {
        anyhow::bail!("自动清理候选项已变化，请重新预览并确认");
    }
    let result = if dry_run || ids.is_empty() {
        None
    } else {
        let result =
            move_approved_to_trash(&home, &report.session_id, &ids, "AUTO", &preview_scope)?;
        let moved: std::collections::HashSet<_> =
            result.moved.iter().map(|item| &item.id).collect();
        report.items.retain(|item| !moved.contains(&item.id));
        report.finalize();
        Some(result)
    };
    Ok(AutoCleanOutcome {
        report,
        candidates,
        result,
        preview_scope,
    })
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
    out.push_str(&format!("删除路径: {}\n", deletion_path(&home)));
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

/// Reports whether descriptor-based moves can open the home volume's Trash.
pub fn deletion_path(home: &std::path::Path) -> &'static str {
    if cleanx_core::safe_fs::ParentDir::open_path(&home.join(".Trash")).is_ok() {
        "通过目录描述符执行 renameatx_np（RENAME_EXCL）"
    } else {
        "无法打开主目录所在卷的废纸篓，同卷清理会停止并保留原文件"
    }
}

pub fn full_disk_access(home: &std::path::Path) -> bool {
    let probes = [
        home.join("Library/Safari"),
        home.join("Library/Mail"),
        std::path::PathBuf::from("/Library/Application Support/com.apple.TCC"),
    ];
    probes.iter().any(|path| std::fs::read_dir(path).is_ok())
}

/// Keeps the size index warm by watching project roots with FSEvents.
///
/// Runs until interrupted and records advisory invalidations. Independent scans
/// recount their targets because the watcher cannot prove continuous coverage.
pub fn watch(extra_roots: &[std::path::PathBuf]) -> Result<()> {
    let home = paths::home_dir()?;
    let settings = Settings::load(&home)?;
    let ruleset = cleanx_core::Ruleset::embedded()?;
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    for raw in &ruleset.project_purge_rules.default_scan_roots {
        if let Ok(path) = cleanx_core::paths::expand_home(raw, &home) {
            if path.is_dir() {
                roots.push(path);
            }
        }
    }
    let all_roots: Vec<String> = settings
        .scan_roots
        .iter()
        .cloned()
        .chain(extra_roots.iter().map(|path| path.display().to_string()))
        .collect();
    for raw in &all_roots {
        if let Ok(path) = cleanx_core::paths::expand_home(raw, &home) {
            if path.is_dir() {
                roots.push(path);
            }
        } else {
            let direct = std::path::PathBuf::from(raw);
            if direct.is_dir() {
                roots.push(direct);
            }
        }
    }
    roots.sort();
    roots.dedup();
    if roots.is_empty() {
        anyhow::bail!("没有可监听的目录，请先设置扫描根目录");
    }

    let index = std::sync::Arc::new(cleanx_core::size_cache::SizeIndex::load(&home));
    let handle = cleanx_core::watch::start(&roots, index.clone())?;
    println!(
        "监听 {} 个目录，索引写入 {}",
        roots.len(),
        cleanx_core::size_cache::SizeIndex::path_for(&home).display()
    );
    for root in &roots {
        println!("  {}", root.display());
    }

    let mut reported = 0usize;
    let manifest = cleanx_core::size_cache::dirty_manifest_path(&home);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let paths = handle.dirty.take();
        if !paths.is_empty() {
            let mut merged = cleanx_core::size_cache::load_dirty(&home);
            for path in paths {
                if !merged.contains(&path) {
                    merged.push(path);
                }
            }
            if merged.len() > 5000 {
                merged.truncate(5000);
            }
            let _ = cleanx_core::size_cache::save_dirty(&home, &merged);
            if merged.len() != reported {
                reported = merged.len();
                println!("待重算子树: {}（{}）", reported, manifest.display());
            }
        }
        let _ = index.persist();
    }
}

/// Compares the latest scan with the one before it.
///
/// The comparison is on disk state, so it reports what actually appeared, grew or
/// disappeared rather than which identifiers changed between two reports.
pub fn scan_diff() -> Result<cleanx_core::diff::ScanDiff> {
    let home = paths::home_dir()?;
    let current = cleanx_core::ScanSession::load(&home)?;
    let current =
        current.ok_or_else(|| anyhow::anyhow!("还没有可用的扫描结果，请先运行 cleanx scan"))?;

    let previous_id = current_session_predecessor(&home, &current)?;
    let previous = match previous_id {
        Some(id) => cleanx_core::ScanSession::require(&home, Some(&id))?,
        None => anyhow::bail!("没有上一份扫描可用于对比，请再扫描一次"),
    };
    Ok(cleanx_core::diff::diff(&previous, &current))
}

fn current_session_predecessor(
    home: &std::path::Path,
    current: &cleanx_core::ScanSession,
) -> Result<Option<String>> {
    let dir = cleanx_core::session::sessions_dir_for(home);
    let mut candidates: Vec<(i128, String)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            if stem == current.session_id {
                continue;
            }
            if let Ok(session) = cleanx_core::ScanSession::require(home, Some(stem)) {
                // Two scans can land in the same second, so treat the earlier file
                // mtime as the tie-breaker instead of dropping the candidate.
                let modified = entry
                    .metadata()
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos() as i128)
                    .unwrap_or(0);
                let key = (session.created_at as i128) * 1_000_000_000 + modified;
                if session.session_id != current.session_id {
                    candidates.push((key, session.session_id));
                }
            }
        }
    }
    candidates.sort_by_key(|(key, _)| std::cmp::Reverse(*key));
    // Skip the current session itself; the newest remaining is the predecessor.
    Ok(candidates
        .into_iter()
        .find(|(_, id)| id != &current.session_id)
        .map(|(_, id)| id))
}

pub fn format_scan_diff(diff: &cleanx_core::diff::ScanDiff) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "与上一次扫描对比（{} → {}）\n",
        &diff.previous_session[..diff.previous_session.len().min(8)],
        &diff.current_session[..diff.current_session.len().min(8)]
    ));
    out.push_str(&format!(
        "总计：{} → {}（{}）\n",
        human_size(diff.before_bytes),
        human_size(diff.after_bytes),
        if diff.change() >= 0 {
            format!("+{}", human_size(diff.change() as u64))
        } else {
            format!("-{}", human_size(diff.change().unsigned_abs()))
        }
    ));
    if diff.is_empty() {
        out.push_str("本次没有任何变化。\n");
        return out;
    }
    for (title, deltas) in [
        ("新增", &diff.added),
        ("变大", &diff.resized),
        ("消失", &diff.removed),
    ] {
        if deltas.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{title}（{}）\n", deltas.len()));
        for delta in deltas.iter().take(20) {
            let change = delta.change();
            out.push_str(&format!(
                "  {} {}  {}\n",
                if change >= 0 { "+" } else { "-" },
                human_size(change.unsigned_abs()),
                delta.path
            ));
        }
        if deltas.len() > 20 {
            out.push_str(&format!("  …还有 {} 项\n", deltas.len() - 20));
        }
    }
    out
}
