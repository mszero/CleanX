mod args;
mod commands;
mod mcp;

use std::process::ExitCode;

use anyhow::Result;

use args::Command;

pub fn cleanx_version() -> &'static str {
    option_env!("CLEANX_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match run(raw) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("错误: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(raw: Vec<String>) -> Result<()> {
    match args::parse(&raw)? {
        Command::Scan(scan) if scan.access_only => {
            let access = commands::scan_access(scan.scope, &scan.roots)?;
            if scan.json {
                println!("{}", serde_json::to_string(&access)?);
            } else {
                print!("{}", commands::format_access(&access));
            }
        }
        Command::Scan(scan) => {
            let report = commands::scan(scan.scope, &scan.roots)?;
            if scan.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", commands::format_scan(&report));
            }
            if scan.diff {
                match commands::scan_diff() {
                    Ok(diff) => {
                        if scan.json {
                            println!("{}", serde_json::to_string_pretty(&diff)?);
                        } else {
                            print!("{}", commands::format_scan_diff(&diff));
                        }
                    }
                    Err(error) => eprintln!("{error}"),
                }
            }
        }
        Command::Diff(diff_args) => {
            let diff = commands::scan_diff()?;
            if diff_args.json {
                println!("{}", serde_json::to_string_pretty(&diff)?);
            } else {
                print!("{}", commands::format_scan_diff(&diff));
            }
        }
        Command::StorageTrash(path, identity) => {
            let report = cleanx_core::trash_ops::trash_storage_entry(&path, identity)?;
            println!("{}", serde_json::to_string(&report)?);
        }
        Command::Trash(trash) => {
            let result = commands::trash(&trash.session_id, &trash.ids)?;
            if trash.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print!("{}", commands::format_trash(&result));
            }
        }
        Command::Dedup(dedup) => {
            let report = commands::dedup(&dedup.dirs, dedup.apply, dedup.min_mb)?;
            if dedup.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", commands::format_dedup(&report));
            }
        }
        Command::Settings(settings) => {
            let resolved = match &settings.action {
                args::SettingsAction::Show => commands::settings_show()?,
                other => commands::settings_apply(other)?,
            };
            if settings.json {
                let payload = serde_json::json!({
                    "settings": resolved,
                    "summary": resolved.description(),
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                print!("{}", commands::settings_summary(&resolved));
            }
        }
        Command::AutoClean(auto) => {
            let commands::AutoCleanOutcome {
                report,
                candidates,
                result,
                preview_scope,
            } = commands::autoclean(auto.dry_run, &auto.root, auto.preview_scope.as_deref())?;
            if auto.json {
                let candidates: Vec<serde_json::Value> = candidates
                    .iter()
                    .map(|item| {
                        serde_json::json!({
                            "id": item.id,
                            "path": item.path,
                            "rule_id": item.rule_id,
                            "size_bytes": item.size_bytes,
                            "age_days": item.age_days,
                        })
                    })
                    .collect();
                let mut output = serde_json::json!({
                    "dry_run": auto.dry_run,
                    "preview_scope": preview_scope,
                    "candidates": candidates,
                    "trash": serde_json::Value::Null,
                    "scan": serde_json::to_value(&report)?,
                });
                if let Some(result) = &result {
                    output["trash"] = serde_json::to_value(result)?;
                }
                let payload = output;
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                print!("{}", commands::format_scan(&report));
                if let Some(result) = result {
                    print!("{}", commands::format_trash(&result));
                } else {
                    println!("预览模式：未执行任何清理。");
                }
            }
        }
        Command::Storage(storage) => {
            let overview = commands::storage_overview()?;
            if storage.json {
                println!("{}", serde_json::to_string_pretty(&overview)?);
            } else {
                print!("{}", commands::format_storage(&overview));
            }
        }
        Command::Usage(usage) => {
            let report = commands::usage_report(usage.path.as_deref())?;
            if usage.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", commands::format_usage(&report));
            }
        }
        Command::Browse(browse) => {
            let report = commands::browse_path(browse.path.as_deref())?;
            if browse.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", commands::format_browse(&report));
            }
        }
        Command::Approve(approve) => match &approve.action {
            args::ApproveAction::List => {
                let home = cleanx_core::paths::home_dir()?;
                let items = cleanx_core::approval::pending(&home)?;
                if approve.json {
                    println!("{}", serde_json::to_string_pretty(&items)?);
                } else if items.is_empty() {
                    println!("暂无待使用的批准令牌");
                } else {
                    for item in items {
                        println!(
                            "{}  ->  {}  ({})",
                            item.operation.as_str(),
                            item.targets.join(", "),
                            item.scope.as_deref().unwrap_or_default()
                        );
                    }
                }
            }
            args::ApproveAction::Issue {
                operation,
                targets,
                scope,
            } => {
                let parsed = cleanx_core::approval::Operation::parse(operation)
                    .ok_or_else(|| anyhow::anyhow!("未知操作类型: {operation}"))?;
                if targets.is_empty() {
                    anyhow::bail!("必须通过 --targets 指定批准的目标");
                }
                let home = cleanx_core::paths::home_dir()?;
                let request = cleanx_core::approval::issue_with_scope(
                    &home,
                    parsed,
                    targets,
                    "CLI",
                    scope.as_deref(),
                )?;
                if approve.json {
                    println!("{}", serde_json::to_string_pretty(&request)?);
                } else {
                    println!("批准令牌: {}", request.token);
                    println!("操作: {}", request.operation.as_str());
                    println!("有效期: {} 秒", request.expires_at - request.issued_at);
                }
            }
        },
        Command::Watch(watch) => commands::watch(&watch.roots)?,
        Command::Apps(apps) => match &apps.action {
            args::AppsAction::List { json } => {
                let report = commands::apps_scan()?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    print!("{}", commands::format_apps(&report.scan));
                }
            }
            args::AppsAction::Uninstall { ids, json, options } => {
                let report = commands::apps_uninstall(ids, *options)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "移入废纸篓 {} 项，共 {}",
                        report.removed.len(),
                        commands::human_bytes(report.reclaimed_bytes)
                    );
                    for entry in &report.registration_changes {
                        println!(
                            "  {} {} · {}",
                            entry.action,
                            entry.target,
                            if entry.success { "完成" } else { "需检查" }
                        );
                    }
                    for failure in &report.failed {
                        println!("  跳过 {}: {}", failure.path, failure.reason);
                    }
                    for warning in &report.warnings {
                        eprintln!("警告: {warning}");
                    }
                }
            }
            args::AppsAction::Forget { packages, json } => {
                let report = commands::apps_forget(packages)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!("已移除 {} 个 pkg 收据", report.removed.len());
                    for failure in &report.failed {
                        println!("  跳过 {}: {}", failure.path, failure.reason);
                    }
                }
            }
            args::AppsAction::Startups { json } => {
                let snapshot =
                    cleanx_core::apps::read_start_items(&cleanx_core::paths::home_dir()?)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&snapshot)?);
                } else {
                    if snapshot.login_unavailable {
                        eprintln!("登录项读取不完整，请检查系统设置中的自动化权限");
                    }
                    for item in snapshot.startup.iter().chain(&snapshot.background) {
                        println!(
                            "[{}] {:<10} {}  {}",
                            if item.enabled { "启用" } else { "禁用" },
                            item.kind,
                            item.name,
                            item.id
                        );
                    }
                }
            }
            args::AppsAction::Toggle { id, enabled } => {
                println!("{}", commands::apps_toggle(id, *enabled)?);
            }
        },
        Command::Audit(audit) => {
            if audit.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&commands::audit_entries(audit.limit)?)?
                );
            } else {
                print!("{}", commands::print_audit(audit.limit)?);
            }
        }
        Command::Rules => print!("{}", commands::print_rules()?),
        Command::Doctor => print!("{}", commands::doctor()?),
        Command::Mcp => mcp::serve()?,
        Command::Version => println!("cleanx {}", cleanx_version()),
        Command::Help => print!("{}", args::usage()),
    }
    Ok(())
}
