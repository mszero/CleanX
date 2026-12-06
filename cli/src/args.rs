use std::path::PathBuf;

use anyhow::{bail, Result};

use cleaner_core::Scope;

#[derive(Debug, Clone)]
pub enum Command {
    Scan(ScanArgs),
    Trash(TrashArgs),
    Dedup(DedupArgs),
    Audit(AuditArgs),
    Rules,
    Doctor,
    Mcp,
    Help,
}

#[derive(Debug, Clone)]
pub struct ScanArgs {
    pub scope: Scope,
    pub roots: Vec<PathBuf>,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct TrashArgs {
    pub session_id: String,
    pub ids: Vec<String>,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct DedupArgs {
    pub dirs: Vec<PathBuf>,
    pub apply: bool,
    pub json: bool,
    pub min_mb: u64,
}

#[derive(Debug, Clone)]
pub struct AuditArgs {
    pub limit: usize,
    pub json: bool,
}

pub const USAGE: &str = "\
cleaner-cli 0.1.0 — 开源 macOS 开发环境清理工具

用法:
  cleaner-cli scan [--scope all|global|projects] [--root <路径>]... [--json]
  cleaner-cli trash --session <会话ID> --ids <ID,ID,...> [--json]
  cleaner-cli dedup --dirs <目录,目录,...> [--min-mb 500] [--apply] [--json]
  cleaner-cli audit [--limit 50] [--json]
  cleaner-cli rules
  cleaner-cli doctor
  cleaner-cli mcp

说明:
  所有清理操作仅移入 macOS 废纸篓，从不执行永久删除。
  清理操作必须携带本次扫描的会话 ID 与项目 ID。
";

pub fn parse(args: &[String]) -> Result<Command> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    let rest = &args[1..];
    match first.as_str() {
        "scan" => Ok(Command::Scan(parse_scan(rest)?)),
        "trash" | "purge" | "clean" => Ok(Command::Trash(parse_trash(rest)?)),
        "dedup" => Ok(Command::Dedup(parse_dedup(rest)?)),
        "audit" => Ok(Command::Audit(parse_audit(rest)?)),
        "rules" => Ok(Command::Rules),
        "doctor" => Ok(Command::Doctor),
        "mcp" | "--mcp" => Ok(Command::Mcp),
        "help" | "-h" | "--help" => Ok(Command::Help),
        "--version" | "-V" => Ok(Command::Help),
        other => bail!("未知命令: {other}\n\n{USAGE}"),
    }
}

fn parse_scan(args: &[String]) -> Result<ScanArgs> {
    let mut scope = Scope::All;
    let mut roots = Vec::new();
    let mut json = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--scope" => {
                let raw = next_value(&mut iter, "--scope")?;
                scope = Scope::parse(&raw)
                    .ok_or_else(|| anyhow::anyhow!("--scope 仅支持 all / global / projects"))?;
            }
            "--root" => roots.push(PathBuf::from(next_value(&mut iter, "--root")?)),
            "--json" => json = true,
            other => bail!("scan 不支持参数: {other}"),
        }
    }
    Ok(ScanArgs { scope, roots, json })
}

fn parse_trash(args: &[String]) -> Result<TrashArgs> {
    let mut session_id = None;
    let mut ids = Vec::new();
    let mut json = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--session" => session_id = Some(next_value(&mut iter, "--session")?),
            "--ids" | "--id" => {
                let raw = next_value(&mut iter, "--ids")?;
                ids.extend(
                    raw.split(',')
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                );
            }
            "--json" => json = true,
            other => bail!("trash 不支持参数: {other}"),
        }
    }
    let session_id = session_id
        .ok_or_else(|| anyhow::anyhow!("必须提供 --session <扫描会话ID>，请先执行 scan"))?;
    if ids.is_empty() {
        bail!("必须通过 --ids 指定本次扫描返回的项目 ID");
    }
    Ok(TrashArgs {
        session_id,
        ids,
        json,
    })
}

fn parse_dedup(args: &[String]) -> Result<DedupArgs> {
    let mut dirs = Vec::new();
    let mut apply = false;
    let mut json = false;
    let mut min_mb = 500u64;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dirs" | "--dir" => {
                let raw = next_value(&mut iter, "--dirs")?;
                dirs.extend(
                    raw.split(',')
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty())
                        .map(PathBuf::from),
                );
            }
            "--min-mb" => {
                let raw = next_value(&mut iter, "--min-mb")?;
                min_mb = raw
                    .parse::<u64>()
                    .map_err(|_| anyhow::anyhow!("--min-mb 必须是正整数"))?;
            }
            "--apply" => apply = true,
            "--json" => json = true,
            other => bail!("dedup 不支持参数: {other}"),
        }
    }
    if dirs.is_empty() {
        bail!("必须通过 --dirs 指定模型目录");
    }
    Ok(DedupArgs {
        dirs,
        apply,
        json,
        min_mb,
    })
}

fn parse_audit(args: &[String]) -> Result<AuditArgs> {
    let mut limit = 50usize;
    let mut json = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--limit" => {
                let raw = next_value(&mut iter, "--limit")?;
                limit = raw
                    .parse::<usize>()
                    .map_err(|_| anyhow::anyhow!("--limit 必须是正整数"))?;
            }
            "--json" => json = true,
            other => bail!("audit 不支持参数: {other}"),
        }
    }
    Ok(AuditArgs { limit, json })
}

fn next_value<'a>(iter: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<String> {
    iter.next()
        .map(|value| value.to_string())
        .ok_or_else(|| anyhow::anyhow!("{flag} 缺少取值"))
}
