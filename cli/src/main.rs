mod args;
mod commands;
mod mcp;

use std::process::ExitCode;

use anyhow::Result;

use args::{Command, USAGE};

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
        Command::Scan(scan) => {
            let report = commands::scan(scan.scope, &scan.roots)?;
            if scan.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", commands::format_scan(&report));
            }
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
                println!("{}", serde_json::to_string_pretty(&resolved)?);
            } else {
                print!("{}", commands::settings_summary(&resolved));
            }
        }
        Command::AutoClean(auto) => {
            let (report, result) = commands::autoclean(auto.dry_run, &auto.root)?;
            if auto.json {
                let mut output = serde_json::json!({
                    "dry_run": auto.dry_run,
                    "candidates": Vec::<serde_json::Value>::new(),
                });
                if let Some(result) = &result {
                    output["moved"] = serde_json::to_value(&result.moved)?;
                    output["failed"] = serde_json::to_value(&result.failed)?;
                    output["undo_hint"] = serde_json::Value::String(result.undo_hint.clone());
                }
                output["scan"] = serde_json::to_value(&report)?;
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
        Command::Version => println!("cleanx {}", env!("CARGO_PKG_VERSION")),
        Command::Help => print!("{USAGE}"),
    }
    Ok(())
}
