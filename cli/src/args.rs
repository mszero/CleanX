use std::path::PathBuf;

use anyhow::{bail, Result};

use cleanx_core::Scope;

#[derive(Debug, Clone)]
pub enum Command {
    Scan(ScanArgs),
    Diff(DiffArgs),
    Trash(TrashArgs),
    StorageTrash(PathBuf, cleanx_core::safe_fs::FileIdentity),
    Dedup(DedupArgs),
    Audit(AuditArgs),
    Settings(SettingsArgs),
    Version,
    AutoClean(AutoCleanArgs),
    Storage(StorageArgs),
    Usage(StorageArgs),
    Browse(BrowseArgs),
    Approve(ApproveArgs),
    Watch(WatchArgs),
    Apps(AppsArgs),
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
    pub diff: bool,
    pub access_only: bool,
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

#[derive(Debug, Clone)]
pub struct SettingsArgs {
    pub action: SettingsAction,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub enum SettingsAction {
    Show,
    Set {
        category: String,
        mode: Option<String>,
        threshold: Option<u32>,
        unit: Option<String>,
        min_mb: Option<u64>,
    },
    Roots {
        add: Vec<PathBuf>,
        remove: Vec<PathBuf>,
    },
    Volumes {
        enabled: bool,
    },
    Vendor {
        vendor: String,
        enabled: bool,
    },
    Reset,
}

#[derive(Debug, Clone)]
pub struct StorageArgs {
    pub json: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DiffArgs {
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct WatchArgs {
    pub roots: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum ApproveAction {
    Issue {
        operation: String,
        targets: Vec<String>,
        scope: Option<String>,
    },
    List,
}

#[derive(Debug, Clone)]
pub struct ApproveArgs {
    pub action: ApproveAction,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct BrowseArgs {
    pub path: Option<String>,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct AppsArgs {
    pub action: AppsAction,
}

#[derive(Debug, Clone)]
pub enum AppsAction {
    List {
        json: bool,
    },
    Uninstall {
        ids: Vec<String>,
        json: bool,
        options: cleanx_core::apps::UninstallOptions,
    },
    Forget {
        packages: Vec<String>,
        json: bool,
    },
    Startups {
        json: bool,
    },
    Toggle {
        id: String,
        enabled: bool,
    },
}

#[derive(Debug, Clone)]
pub struct AutoCleanArgs {
    pub preview_scope: Option<String>,
    pub dry_run: bool,
    pub json: bool,
    pub root: Vec<PathBuf>,
}

pub fn usage() -> String {
    format!(
        "cleanx {} — 开源 macOS 开发环境清理工具

用法:
  cleanx scan [--scope all|global|projects] [--root <路径>]... [--diff | --access-only] [--json]
  cleanx diff [--json]               对比最近两次扫描的变化
  cleanx trash --session <会话ID> --ids <ID,ID,...> [--json]
  cleanx dedup --dirs <目录,目录,...> [--min-mb 500] [--apply] [--json]
  cleanx audit [--limit 50] [--json]
  cleanx settings [--json]
  cleanx settings set --category dev|ai|projects [--mode off|notify|auto] [--threshold 14] [--unit days|months] [--min-mb 100]
  cleanx settings roots [--add <目录>] [--remove <目录>]
  cleanx settings vendor --vendor ollama|hugging_face --enable|--disable
  cleanx settings volumes --enable|--disable   允许清理外置卷（默认关闭）
  cleanx storage [--json]
  cleanx usage [--path <目录>] [--json]
  cleanx browse [--path <目录>] [--json]
  cleanx approve --operation trash|uninstall|dedup|startup|auto_clean|settings --targets <目标,目标> --scope-detail <参数> [--json]
  cleanx approve --list [--json]
  cleanx watch [--root <目录>]...   常驻监听并维护体积索引
  cleanx apps [--json]
  cleanx apps uninstall --ids <ID,ID,...> [--reset-privacy] [--remove-startup] [--json]
  cleanx apps forget --pkg <收据ID,收据ID> [--json]
  cleanx apps startups [--json]
  cleanx apps toggle --id <启动项> --enable|--disable
  cleanx settings reset
  cleanx autoclean [--dry-run] [--root <目录>]... [--json]
  cleanx rules
  cleanx doctor
  cleanx mcp

说明:
  所有清理操作仅移入 macOS 废纸篓，从不执行永久删除。
  清理操作必须携带本次扫描的会话 ID 与项目 ID。
",
        crate::cleanx_version()
    )
}

pub fn parse(args: &[String]) -> Result<Command> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    let rest = &args[1..];
    match first.as_str() {
        "scan" => Ok(Command::Scan(parse_scan(rest)?)),
        "diff" => Ok(Command::Diff(parse_diff(rest)?)),
        "trash" | "purge" | "clean" => Ok(Command::Trash(parse_trash(rest)?)),
        "dedup" => Ok(Command::Dedup(parse_dedup(rest)?)),
        "audit" => Ok(Command::Audit(parse_audit(rest)?)),
        "settings" => Ok(Command::Settings(parse_settings(rest)?)),
        "autoclean" | "auto" => Ok(Command::AutoClean(parse_autoclean(rest)?)),
        "storage-trash" => match rest {
            [confirmed, path, identity] if confirmed == "--confirmed" => Ok(Command::StorageTrash(
                PathBuf::from(path),
                serde_json::from_str(identity)?,
            )),
            _ => bail!("需要确认单项路径及扫描时的文件身份"),
        },
        "storage" => Ok(Command::Storage(StorageArgs {
            json: rest.iter().any(|arg| arg == "--json"),
            path: flag_value(rest, "--path"),
        })),
        "usage" => Ok(Command::Usage(StorageArgs {
            json: rest.iter().any(|arg| arg == "--json"),
            path: flag_value(rest, "--path"),
        })),
        "browse" | "du" => Ok(Command::Browse(parse_browse(rest)?)),
        "approve" => Ok(Command::Approve(parse_approve(rest)?)),
        "watch" => Ok(Command::Watch(parse_watch(rest)?)),
        "apps" | "uninstall" => Ok(Command::Apps(parse_apps(rest)?)),
        "rules" => Ok(Command::Rules),
        "doctor" => Ok(Command::Doctor),
        "mcp" | "--mcp" => Ok(Command::Mcp),
        "help" | "-h" | "--help" => Ok(Command::Help),
        "--version" | "-V" | "version" => Ok(Command::Version),
        other => bail!("未知命令: {other}\n\n{}", usage()),
    }
}

fn parse_scan(args: &[String]) -> Result<ScanArgs> {
    let mut scope = Scope::All;
    let mut roots = Vec::new();
    let mut json = false;
    let mut diff = false;
    let mut access_only = false;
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
            "--diff" => diff = true,
            "--access-only" => access_only = true,
            other => bail!("scan 不支持参数: {other}"),
        }
    }
    if access_only && diff {
        bail!("--access-only 不能与 --diff 同时使用");
    }
    Ok(ScanArgs {
        access_only,
        scope,
        roots,
        json,
        diff,
    })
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

fn parse_settings(args: &[String]) -> Result<SettingsArgs> {
    let mut json = false;
    let mut filtered: Vec<String> = Vec::new();
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            filtered.push(arg.clone());
        }
    }
    let filtered_refs: Vec<String> = filtered.clone();
    let filtered: Vec<&str> = filtered_refs.iter().map(String::as_str).collect();
    let action = match filtered.first().copied() {
        None | Some("show") => SettingsAction::Show,
        Some("set") => {
            let mut category = None;
            let mut mode = None;
            let mut threshold = None;
            let mut unit = None;
            let mut min_mb = None;
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--category" => category = Some(next_owned(&mut iter, "--category")?),
                    "--mode" => mode = Some(next_owned(&mut iter, "--mode")?),
                    "--threshold" => {
                        let raw = next_owned(&mut iter, "--threshold")?;
                        threshold = Some(
                            raw.parse::<u32>()
                                .map_err(|_| anyhow::anyhow!("--threshold 必须是正整数"))?,
                        );
                    }
                    "--unit" => unit = Some(next_owned(&mut iter, "--unit")?),
                    "--min-mb" => {
                        let raw = next_owned(&mut iter, "--min-mb")?;
                        min_mb = Some(
                            raw.parse::<u64>()
                                .map_err(|_| anyhow::anyhow!("--min-mb 必须是正整数"))?,
                        );
                    }
                    other => bail!("settings set 不支持参数: {other}"),
                }
            }
            let category = category.ok_or_else(|| anyhow::anyhow!("必须提供 --category"))?;
            SettingsAction::Set {
                category,
                mode,
                threshold,
                unit,
                min_mb,
            }
        }
        Some("roots") => {
            let mut add = Vec::new();
            let mut remove = Vec::new();
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--add" => add.push(PathBuf::from(next_owned(&mut iter, "--add")?)),
                    "--remove" => remove.push(PathBuf::from(next_owned(&mut iter, "--remove")?)),
                    other => bail!("settings roots 不支持参数: {other}"),
                }
            }
            SettingsAction::Roots { add, remove }
        }
        Some("vendor") => {
            let mut vendor = None;
            let mut enabled = true;
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--vendor" => vendor = Some(next_owned(&mut iter, "--vendor")?),
                    "--enable" => enabled = true,
                    "--disable" => enabled = false,
                    other => bail!("settings vendor 不支持参数: {other}"),
                }
            }
            SettingsAction::Vendor {
                vendor: vendor.ok_or_else(|| anyhow::anyhow!("必须提供 --vendor"))?,
                enabled,
            }
        }
        Some("volumes") => {
            let mut enabled = None;
            for arg in &filtered[1..] {
                match *arg {
                    "--enable" => enabled = Some(true),
                    "--disable" => enabled = Some(false),
                    other => bail!("settings volumes 不支持参数: {other}"),
                }
            }
            SettingsAction::Volumes {
                enabled: enabled
                    .ok_or_else(|| anyhow::anyhow!("必须指定 --enable 或 --disable"))?,
            }
        }
        Some("reset") => SettingsAction::Reset,
        Some(other) => bail!("未知 settings 子命令: {other}"),
    };
    Ok(SettingsArgs { action, json })
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let index = args.iter().position(|arg| arg == flag)?;
    args.get(index + 1).cloned()
}

fn parse_diff(args: &[String]) -> Result<DiffArgs> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => bail!("diff 不支持参数: {other}"),
        }
    }
    Ok(DiffArgs { json })
}

fn parse_watch(args: &[String]) -> Result<WatchArgs> {
    let mut roots = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--root" => roots.push(PathBuf::from(next_value(&mut iter, "--root")?)),
            other => bail!("watch 不支持参数: {other}"),
        }
    }
    Ok(WatchArgs { roots })
}

fn parse_approve(args: &[String]) -> Result<ApproveArgs> {
    let mut operation = None;
    let mut targets = Vec::new();
    let mut list = false;
    let mut json = false;
    let mut scope = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--operation" => operation = Some(next_value(&mut iter, "--operation")?),
            "--scope-detail" => scope = Some(next_value(&mut iter, "--scope-detail")?),
            "--target" => targets.push(next_value(&mut iter, "--target")?),
            "--targets" => {
                let raw = next_value(&mut iter, "--targets")?;
                targets.extend(
                    raw.split(',')
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                );
            }
            "--list" => list = true,
            "--json" => json = true,
            other => bail!("approve 不支持参数: {other}"),
        }
    }
    let action = if list {
        ApproveAction::List
    } else {
        ApproveAction::Issue {
            operation: operation.ok_or_else(|| anyhow::anyhow!("必须提供 --operation"))?,
            targets,
            scope,
        }
    };
    Ok(ApproveArgs { action, json })
}

fn parse_browse(args: &[String]) -> Result<BrowseArgs> {
    let mut path = None;
    let mut json = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--path" | "-p" => path = Some(next_value(&mut iter, "--path")?),
            "--json" => json = true,
            other => bail!("browse 不支持参数: {other}"),
        }
    }
    Ok(BrowseArgs { path, json })
}

fn parse_apps(args: &[String]) -> Result<AppsArgs> {
    let json = args.iter().any(|arg| arg == "--json");
    let filtered: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json")
        .collect();
    let action = match filtered.first().copied() {
        None | Some("list") => AppsAction::List { json },
        Some("uninstall") | Some("remove") => {
            let mut ids = Vec::new();
            let mut options = cleanx_core::apps::UninstallOptions::default();
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--ids" | "--id" => {
                        let raw = next_owned(&mut iter, "--ids")?;
                        ids.extend(
                            raw.split(',')
                                .map(|value| value.trim().to_string())
                                .filter(|value| !value.is_empty()),
                        );
                    }
                    "--reset-privacy" => options.reset_privacy = true,
                    "--remove-startup" => options.remove_startup = true,
                    other => bail!("apps uninstall 不支持参数: {other}"),
                }
            }
            if ids.is_empty() {
                bail!("必须通过 --ids 指定扫描返回的应用 ID");
            }
            AppsAction::Uninstall { ids, json, options }
        }
        Some("forget") => {
            let mut packages = Vec::new();
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--pkg" | "--packages" => {
                        let raw = next_owned(&mut iter, "--pkg")?;
                        packages.extend(
                            raw.split(',')
                                .map(|value| value.trim().to_string())
                                .filter(|value| !value.is_empty()),
                        );
                    }
                    other => bail!("apps forget 不支持参数: {other}"),
                }
            }
            if packages.is_empty() {
                bail!("必须通过 --pkg 指定 pkg 收据");
            }
            AppsAction::Forget { packages, json }
        }
        Some("startups") | Some("startup") => AppsAction::Startups { json },
        Some("toggle") => {
            let mut id = None;
            let mut enabled = true;
            let mut iter = filtered[1..].iter().copied();
            while let Some(arg) = iter.next() {
                match arg {
                    "--id" => id = Some(next_owned(&mut iter, "--id")?),
                    "--enable" => enabled = true,
                    "--disable" => enabled = false,
                    other => bail!("apps toggle 不支持参数: {other}"),
                }
            }
            AppsAction::Toggle {
                id: id.ok_or_else(|| anyhow::anyhow!("必须提供 --id"))?,
                enabled,
            }
        }
        Some(other) => bail!("未知 apps 子命令: {other}"),
    };
    Ok(AppsArgs { action })
}

fn parse_autoclean(args: &[String]) -> Result<AutoCleanArgs> {
    let mut preview_scope = None;
    let mut dry_run = false;
    let mut json = false;
    let mut root = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--preview-scope" => preview_scope = Some(next_value(&mut iter, "--preview-scope")?),
            "--json" => json = true,
            "--root" => root.push(PathBuf::from(next_value(&mut iter, "--root")?)),
            other => bail!("autoclean 不支持参数: {other}"),
        }
    }
    Ok(AutoCleanArgs {
        preview_scope,
        dry_run,
        json,
        root,
    })
}

fn next_owned<'a>(iter: &mut impl Iterator<Item = &'a str>, flag: &str) -> Result<String> {
    iter.next()
        .map(|value| value.to_string())
        .ok_or_else(|| anyhow::anyhow!("{flag} 缺少取值"))
}

fn next_value<'a>(iter: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<String> {
    iter.next()
        .map(|value| value.to_string())
        .ok_or_else(|| anyhow::anyhow!("{flag} 缺少取值"))
}
