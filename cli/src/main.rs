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
        Command::Help => print!("{USAGE}"),
    }
    Ok(())
}
