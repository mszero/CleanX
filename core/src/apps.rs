use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::bytes_to_mb;
use crate::paths::{home_dir, normalize_lexical};
use crate::size::dir_size;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub bytes: u64,
    pub mb: f64,
    pub version: Option<String>,
    pub bundle_id: Option<String>,
    pub receipt_ids: Vec<String>,
    pub leftovers: Vec<LeftoverItem>,
    pub running: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverItem {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub source: String,
    pub enabled: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppScanReport {
    pub session_id: String,
    pub scanned_at: String,
    pub apps: Vec<AppItem>,
    pub startup_items: Vec<StartItem>,
    pub background_items: Vec<StartItem>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemovalReport {
    pub removed: Vec<String>,
    pub failed: Vec<RemovalFailure>,
    pub reclaimed_bytes: u64,
    pub reclaimed_mb: f64,
    #[serde(default)]
    pub audit_broken: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemovalFailure {
    pub path: String,
    pub reason: String,
}

pub fn scan_home(home: &Path) -> Result<AppScanReport> {
    let mut apps = Vec::new();
    for root in app_roots(home) {
        if let Ok(read_dir) = fs::read_dir(&root) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("app") {
                    continue;
                }
                if let Some(app) = app_from_bundle(&path) {
                    apps.push(app);
                }
            }
        }
    }
    let receipts = receipt_index();
    let mut notes = Vec::new();
    for app in &mut apps {
        if let Some(bundle_id) = &app.bundle_id {
            if let Some(ids) = receipts.get(bundle_id) {
                app.receipt_ids = ids.clone();
                app.kind = "pkg".to_string();
            }
        }
        app.leftovers = leftover_paths(home, app)
            .into_iter()
            .map(probe_leftover)
            .filter(|item| item.bytes > 0)
            .collect();
        app.running = app.path.ends_with(".app") && is_running(&app.name);
    }
    if receipts.is_empty() {
        notes.push("未读取到 pkg 收据，安装包识别可能不完整".to_string());
    }
    apps.sort_by_key(|app| std::cmp::Reverse(app.bytes));
    let (startup_items, background_items) = start_items(home)?;
    Ok(AppScanReport {
        session_id: uuid::Uuid::new_v4().to_string(),
        scanned_at: crate::session::now_rfc3339(),
        apps,
        startup_items,
        background_items,
        notes,
    })
}

fn app_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/Applications/Utilities"),
    ]
}

fn app_from_bundle(path: &Path) -> Option<AppItem> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    if !meta.is_dir() {
        return None;
    }
    if !path.join("Contents").is_dir() {
        return None;
    }
    let plist = read_plist(path.join("Contents/Info.plist"));
    let dict = plist.as_ref().and_then(|value| value.as_dictionary());
    let name = dict
        .and_then(|dict| dict.get("CFBundleDisplayName"))
        .and_then(|value| value.as_string())
        .map(|value| value.to_string())
        .or_else(|| {
            dict.and_then(|dict| dict.get("CFBundleName"))
                .and_then(|value| value.as_string())
                .map(|value| value.to_string())
        })
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("App")
                .to_string()
        });
    let bundle_id = dict
        .and_then(|dict| dict.get("CFBundleIdentifier"))
        .and_then(|value| value.as_string())
        .map(|value| value.to_string());
    let version = dict
        .and_then(|dict| dict.get("CFBundleShortVersionString"))
        .and_then(|value| value.as_string())
        .map(|value| value.to_string());
    let bytes = dir_size(path);
    Some(AppItem {
        id: stable_id(path),
        name,
        path: path.display().to_string(),
        kind: "app".to_string(),
        bytes,
        mb: bytes_to_mb(bytes),
        version,
        bundle_id,
        receipt_ids: Vec::new(),
        leftovers: Vec::new(),
        running: false,
        description: "应用程序包".to_string(),
    })
}

fn stable_id(path: &Path) -> String {
    let digest = blake3::hash(path.display().to_string().as_bytes());
    digest.to_hex().to_string()[..32].to_string()
}

fn read_plist(path: PathBuf) -> Option<plist::Value> {
    let data = fs::read(path).ok()?;
    plist::from_bytes::<plist::Value>(&data).ok()
}

fn receipt_index() -> std::collections::HashMap<String, Vec<String>> {
    let mut index: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let Ok(output) = Command::new("pkgutil").args(["--pkgs"]).output() else {
        return index;
    };
    if !output.status.success() {
        return index;
    }
    let packages: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .filter(|line| !line.starts_with("com.apple."))
        .collect();
    let mut handles = Vec::new();
    for package in packages {
        let handle = std::thread::spawn(move || {
            let info = run_with_timeout("pkgutil", &["--pkg-info", &package], 6)?;
            if !info.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&info.stdout).to_string();
            text.lines()
                .find_map(|line| {
                    line.strip_prefix("location:")
                        .map(|value| value.trim().to_string())
                })
                .filter(|location| !location.is_empty())
                .map(|location| (location, package))
        });
        handles.push(handle);
        if handles.len() >= 12 {
            for handle in handles.drain(..) {
                if let Ok(Some((location, package))) = handle.join() {
                    index.entry(location).or_default().push(package);
                }
            }
        }
    }
    for handle in handles {
        if let Ok(Some((location, package))) = handle.join() {
            index.entry(location).or_default().push(package);
        }
    }
    index
}

fn run_with_timeout(program: &str, args: &[&str], seconds: u64) -> Option<std::process::Output> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(_) => return None,
        }
    }
}

fn leftover_paths(home: &Path, app: &AppItem) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let support = home.join("Library/Application Support");
    let caches = home.join("Library/Caches");
    let prefs = home.join("Library/Preferences");
    let containers = home.join("Library/Containers");
    let group_containers = home.join("Library/Group Containers");
    let saved_state = home.join("Library/Saved Application State");
    let logs = home.join("Library/Logs");
    let appp = home.join("Library/Application Support");

    if let Some(bundle) = &app.bundle_id {
        let candidates = [
            caches.join(bundle),
            prefs.join(format!("{bundle}.plist")),
            containers.join(bundle),
            saved_state.join(format!("{bundle}.savedState")),
            logs.join(&app.name),
            appp.join(bundle),
        ];
        for candidate in candidates {
            if candidate.exists() {
                paths.push(candidate);
            }
        }
        if let Ok(read_dir) = fs::read_dir(&group_containers) {
            for entry in read_dir.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name == *bundle || name.starts_with(&format!("{bundle}.")) {
                    paths.push(entry.path());
                }
            }
        }
    }
    for root in [&support, &prefs] {
        if let Ok(read_dir) = fs::read_dir(root) {
            for entry in read_dir.flatten() {
                let file_name = entry.file_name().to_string_lossy().to_string();
                let stem = file_name.trim_end_matches(".plist");
                if stem == app.name {
                    if entry.path() == Path::new(&app.path) {
                        continue;
                    }
                    paths.push(entry.path());
                }
            }
        }
    }
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| {
            let normalized = normalize_lexical(path);
            seen.insert(normalized)
        })
        .collect()
}

fn probe_leftover(path: PathBuf) -> LeftoverItem {
    let bytes = match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => dir_size(&path),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    };
    LeftoverItem {
        path: path.display().to_string(),
        bytes,
    }
}

fn is_running(name: &str) -> bool {
    let Ok(output) = Command::new("pgrep").args(["-x", name]).output() else {
        return false;
    };
    output.status.success()
}

fn start_items(home: &Path) -> Result<(Vec<StartItem>, Vec<StartItem>)> {
    let mut startup = Vec::new();
    let mut background = Vec::new();

    let agents = [
        home.join("Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
    ];
    for root in agents {
        let Ok(read_dir) = fs::read_dir(&root) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("plist") {
                continue;
            }
            let label = plist_label(&path).unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("LaunchAgent")
                    .to_string()
            });
            let is_daemon = root == Path::new("/Library/LaunchDaemons");
            let disabled = launchctl_disabled(&label);
            let item = StartItem {
                id: format!("launch:{}", label),
                name: label.clone(),
                kind: if is_daemon {
                    "daemon".to_string()
                } else {
                    "agent".to_string()
                },
                path: path.display().to_string(),
                source: if root.starts_with(home) {
                    "user".to_string()
                } else {
                    "system".to_string()
                },
                enabled: !disabled,
                description: if is_daemon {
                    "后台系统服务".to_string()
                } else {
                    "登录时自动运行".to_string()
                },
            };
            if is_daemon {
                background.push(item);
            } else {
                startup.push(item);
            }
        }
    }

    if let Ok(entries) = Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to get the name of every login item",
        ])
        .output()
    {
        if entries.status.success() {
            let text = String::from_utf8_lossy(&entries.stdout);
            for name in text
                .split(',')
                .map(|item| item.trim())
                .filter(|item| !item.is_empty())
            {
                startup.push(StartItem {
                    id: format!("login:{name}"),
                    name: name.to_string(),
                    kind: "login_item".to_string(),
                    path: String::new(),
                    source: "user".to_string(),
                    enabled: true,
                    description: "登录项（在系统设置 › 通用 › 登录项中管理）".to_string(),
                });
            }
        }
    }

    let mut seen = HashSet::new();
    startup.retain(|item| seen.insert(item.id.clone()));
    background.retain(|item| seen.insert(item.id.clone()));
    Ok((startup, background))
}

fn plist_label(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    let dict = plist::from_bytes::<plist::Value>(&data).ok()?;
    dict.as_dictionary()?
        .get("Label")?
        .as_string()
        .map(|value| value.to_string())
}

fn launchctl_disabled(label: &str) -> bool {
    let Ok(output) = Command::new("launchctl")
        .args(["print-disabled", &format!("gui/{}", uid())])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout).contains(&format!("\"{}\" => disabled", label))
}

fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn remove_apps(
    home: &Path,
    session: &AppScanReport,
    ids: &[String],
    source: &str,
) -> Result<RemovalReport> {
    use crate::audit::{AuditLog, PHASE_FAILED, PHASE_PREPARE, PHASE_SUCCESS};
    use crate::safe_fs;
    use crate::trash_ops::delete_to_trash;

    let mut audit = AuditLog::open(home)?;
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    let mut reclaimed = 0u64;
    let mut warnings = Vec::new();
    let mut audit_broken = false;

    for id in ids {
        if audit_broken {
            failed.push(RemovalFailure {
                path: String::new(),
                reason: "审计日志不可写，已停止卸载".to_string(),
            });
            continue;
        }
        let Some(app) = session.apps.iter().find(|app| &app.id == id) else {
            failed.push(RemovalFailure {
                path: String::new(),
                reason: "应用不在本次扫描结果中".to_string(),
            });
            continue;
        };
        if app.running {
            failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: "应用正在运行，请先退出".to_string(),
            });
            continue;
        }

        let bundle = match safe_fs::guard_in(
            Path::new(&app.path),
            home,
            safe_fs::PathScope::HomeAndApplications,
        ) {
            Ok(bundle) => bundle,
            Err(error) => {
                failed.push(RemovalFailure {
                    path: app.path.clone(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        let parent_ok = bundle
            .lexical
            .parent()
            .map(|parent| {
                parent == Path::new("/Applications")
                    || parent == Path::new("/Applications/Utilities")
            })
            .unwrap_or(false);
        if !parent_ok {
            failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: "仅允许卸载 Applications 目录中的应用".to_string(),
            });
            continue;
        }

        let operation = format!("uninstall:{}", app.path);
        if let Err(error) = audit.transition(
            source,
            "UNINSTALL_APP",
            PHASE_PREPARE,
            &operation,
            Path::new(&app.path),
            app.bytes,
        ) {
            audit_broken = true;
            failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: format!("审计写入失败，已熔断: {error}"),
            });
            continue;
        }

        if let Err(error) = safe_fs::still_matches(&bundle) {
            let _ = audit.transition(
                source,
                "UNINSTALL_APP",
                PHASE_FAILED,
                &operation,
                Path::new(&app.path),
                app.bytes,
            );
            failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: error.to_string(),
            });
            continue;
        }

        match delete_to_trash(&bundle.real) {
            Ok(()) => {
                removed.push(app.path.clone());
                reclaimed += bundle.size_bytes;
                let _ = audit.transition(
                    source,
                    "UNINSTALL_APP",
                    PHASE_SUCCESS,
                    &operation,
                    Path::new(&app.path),
                    bundle.size_bytes,
                );

                for leftover in &app.leftovers {
                    match safe_fs::guard(Path::new(&leftover.path), home, false) {
                        Ok(item) => {
                            let op = format!("leftover:{}", leftover.path);
                            if audit
                                .transition(
                                    source,
                                    "UNINSTALL_LEFTOVER",
                                    PHASE_PREPARE,
                                    &op,
                                    Path::new(&leftover.path),
                                    item.size_bytes,
                                )
                                .is_err()
                            {
                                audit_broken = true;
                                warnings.push("审计日志不可写，残留清理已停止".to_string());
                                break;
                            }
                            if safe_fs::still_matches(&item).is_err()
                                || delete_to_trash(&item.real).is_err()
                            {
                                let _ = audit.transition(
                                    source,
                                    "UNINSTALL_LEFTOVER",
                                    PHASE_FAILED,
                                    &op,
                                    Path::new(&leftover.path),
                                    item.size_bytes,
                                );
                                failed.push(RemovalFailure {
                                    path: leftover.path.clone(),
                                    reason: "残留文件在校验后被修改，已跳过".to_string(),
                                });
                                continue;
                            }
                            removed.push(leftover.path.clone());
                            reclaimed += item.size_bytes;
                            let _ = audit.transition(
                                source,
                                "UNINSTALL_LEFTOVER",
                                PHASE_SUCCESS,
                                &op,
                                Path::new(&leftover.path),
                                item.size_bytes,
                            );
                        }
                        Err(error) => failed.push(RemovalFailure {
                            path: leftover.path.clone(),
                            reason: error.to_string(),
                        }),
                    }
                }
            }
            Err(error) => {
                let _ = audit.transition(
                    source,
                    "UNINSTALL_APP",
                    PHASE_FAILED,
                    &operation,
                    Path::new(&app.path),
                    app.bytes,
                );
                failed.push(RemovalFailure {
                    path: app.path.clone(),
                    reason: error.to_string(),
                });
            }
        }
    }
    Ok(RemovalReport {
        removed,
        failed,
        reclaimed_bytes: reclaimed,
        reclaimed_mb: bytes_to_mb(reclaimed),
        audit_broken,
        warnings,
    })
}

pub fn forget_packages(packages: &[String], home: &Path, source: &str) -> Result<RemovalReport> {
    use crate::audit::AuditLog;

    let mut audit = AuditLog::open(home)?;
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    for package in packages {
        if !valid_package(package) {
            failed.push(RemovalFailure {
                path: package.clone(),
                reason: "收据标识非法".to_string(),
            });
            continue;
        }
        let operation = format!("pkg-forget:{package}");
        if let Err(error) = audit.transition(
            source,
            "FORGET_PKG",
            crate::audit::PHASE_PREPARE,
            &operation,
            Path::new(package),
            0,
        ) {
            return Err(error.context("审计日志不可写，已停止 pkg 收据移除"));
        }
        match Command::new("sudo")
            .args(["-n", "pkgutil", "--forget", package])
            .output()
        {
            Ok(output) if output.status.success() => {
                removed.push(package.clone());
                let _ = audit.transition(
                    source,
                    "FORGET_PKG",
                    crate::audit::PHASE_SUCCESS,
                    &operation,
                    Path::new(package),
                    0,
                );
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                failed.push(RemovalFailure {
                    path: package.clone(),
                    reason: if stderr.is_empty() {
                        "需要管理员权限（sudo）".to_string()
                    } else {
                        stderr
                    },
                });
            }
            Err(error) => failed.push(RemovalFailure {
                path: package.clone(),
                reason: error.to_string(),
            }),
        }
    }
    Ok(RemovalReport {
        removed,
        failed,
        reclaimed_bytes: 0,
        reclaimed_mb: 0.0,
        audit_broken: false,
        warnings: Vec::new(),
    })
}

pub fn remove_pkg(
    session: &AppScanReport,
    ids: &[String],
    home: &Path,
    source: &str,
) -> Result<RemovalReport> {
    use crate::audit::AuditLog;

    let mut audit = AuditLog::open(home)?;
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    let reclaimed = 0u64;
    for id in ids {
        let Some(app) = session.apps.iter().find(|app| &app.id == id) else {
            failed.push(RemovalFailure {
                path: String::new(),
                reason: "安装包不在本次扫描结果中".to_string(),
            });
            continue;
        };
        if app.receipt_ids.is_empty() {
            failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: "没有对应的 pkg 收据".to_string(),
            });
            continue;
        }
        for package in &app.receipt_ids {
            if !valid_package(package) {
                failed.push(RemovalFailure {
                    path: package.clone(),
                    reason: "收据标识非法".to_string(),
                });
                continue;
            }
            let output = Command::new("sudo")
                .args(["-n", "pkgutil", "--forget", package])
                .output();
            match output {
                Ok(output) if output.status.success() => {
                    removed.push(package.clone());
                    let _ = audit.transition_with_session(
                        source,
                        "FORGET_PKG",
                        crate::audit::PHASE_SUCCESS,
                        &format!("pkg-forget:{package}"),
                        Path::new(package),
                        0,
                        &session.session_id,
                    );
                }
                Ok(output) => {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    failed.push(RemovalFailure {
                        path: package.clone(),
                        reason: if stderr.is_empty() {
                            "需要管理员权限（sudo）".to_string()
                        } else {
                            stderr
                        },
                    });
                }
                Err(error) => failed.push(RemovalFailure {
                    path: package.clone(),
                    reason: error.to_string(),
                }),
            }
        }
    }
    Ok(RemovalReport {
        removed,
        failed,
        reclaimed_bytes: reclaimed,
        reclaimed_mb: 0.0,
        audit_broken: false,
        warnings: Vec::new(),
    })
}

fn valid_package(package: &str) -> bool {
    !package.is_empty()
        && package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ".-_".contains(ch))
}

pub fn set_startup_enabled(
    home: &Path,
    item_id: &str,
    enabled: bool,
    source: &str,
) -> Result<String> {
    use crate::audit::AuditLog;

    let (startup, background) = start_items(home)?;
    let item = startup
        .iter()
        .chain(background.iter())
        .find(|item| item.id == item_id)
        .context("未找到该启动项")?;
    if item.kind == "login_item" {
        anyhow::bail!("登录项需要系统权限管理，请在「系统设置 › 通用 › 登录项」中调整");
    }
    if !item.path.starts_with("/Library") && !item.path.starts_with(&home.display().to_string()) {
        anyhow::bail!("启动项路径不在受控范围");
    }
    let uid = uid();
    let domain = if item.path.contains("/LaunchDaemons/") {
        "system".to_string()
    } else {
        format!("gui/{uid}")
    };
    let label = item.name.clone();
    let args = if enabled {
        vec!["enable".to_string(), format!("{domain}/{label}")]
    } else {
        vec!["disable".to_string(), format!("{domain}/{label}")]
    };
    {
        let mut preflight = AuditLog::open(home)?;
        preflight
            .transition(
                source,
                if enabled {
                    "ENABLE_STARTUP"
                } else {
                    "DISABLE_STARTUP"
                },
                crate::audit::PHASE_PREPARE,
                &format!("startup:{}", item.id),
                Path::new(&item.path),
                0,
            )
            .context("审计日志不可写，已停止启动项修改")?;
    }

    let mut command = Command::new("launchctl");
    command.args(&args);
    let output = if item.path.starts_with("/Library/LaunchDaemons") {
        Command::new("sudo")
            .args(["-n", "launchctl"])
            .args(&args)
            .output()
    } else {
        command.output()
    };
    let output = output.context("无法执行 launchctl")?;
    let mut audit = AuditLog::open(home)?;
    let action = if enabled {
        "ENABLE_STARTUP"
    } else {
        "DISABLE_STARTUP"
    };
    let operation = format!("startup:{}", item.id);
    let phase = if output.status.success() {
        crate::audit::PHASE_SUCCESS
    } else {
        crate::audit::PHASE_FAILED
    };
    audit
        .transition(source, action, phase, &operation, Path::new(&item.path), 0)
        .context("审计日志不可写")?;

    if output.status.success() {
        Ok(format!(
            "{} 已{}",
            label,
            if enabled { "启用" } else { "禁用" }
        ))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!(if stderr.is_empty() {
            "需要管理员权限".to_string()
        } else {
            stderr
        })
    }
}

pub fn home_path() -> Result<PathBuf> {
    home_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, body: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    fn app_with(bundle: Option<&str>, name: &str) -> AppItem {
        AppItem {
            id: "app-1".into(),
            name: name.into(),
            path: "/Applications/Test.app".into(),
            kind: "app".into(),
            bytes: 1,
            mb: 0.0,
            version: None,
            bundle_id: bundle.map(str::to_string),
            receipt_ids: Vec::new(),
            leftovers: Vec::new(),
            running: false,
            description: String::new(),
        }
    }

    #[test]
    fn prefix_named_directories_are_not_leftovers() {
        let home = tempfile::tempdir().unwrap();
        write(
            &home
                .path()
                .join("Library/Application Support/Code Helper/data"),
            b"x",
        );
        write(
            &home.path().join("Library/Application Support/Code/data"),
            b"x",
        );

        let app = app_with(None, "Code");
        let leftovers: Vec<String> = leftover_paths(home.path(), &app)
            .into_iter()
            .map(|path| path.display().to_string())
            .collect();

        assert!(leftovers
            .iter()
            .any(|path| path.ends_with("Application Support/Code")));
        assert!(
            !leftovers.iter().any(|path| path.contains("Code Helper")),
            "前缀相同的其他软件不应被识别为残留"
        );
    }

    #[test]
    fn bundle_match_requires_exact_group_container() {
        let home = tempfile::tempdir().unwrap();
        write(
            &home
                .path()
                .join("Library/Group Containers/com.example.app.shared/x"),
            b"x",
        );
        write(
            &home
                .path()
                .join("Library/Group Containers/com.example.appother/x"),
            b"x",
        );

        let app = app_with(Some("com.example.app"), "Example");
        let leftovers: Vec<String> = leftover_paths(home.path(), &app)
            .into_iter()
            .map(|path| path.display().to_string())
            .collect();

        assert!(leftovers
            .iter()
            .any(|path| path.contains("com.example.app.shared")));
        assert!(!leftovers
            .iter()
            .any(|path| path.contains("com.example.appother")));
    }

    #[test]
    fn uninstall_rejects_outside_applications() {
        let home = tempfile::tempdir().unwrap();
        let stray = home.path().join("Fake.app");
        std::fs::create_dir_all(stray.join("Contents")).unwrap();
        let mut app = app_with(Some("com.example.fake"), "Fake");
        app.path = stray.display().to_string();
        let session = AppScanReport {
            session_id: "s".into(),
            scanned_at: String::new(),
            apps: vec![app],
            startup_items: Vec::new(),
            background_items: Vec::new(),
            notes: Vec::new(),
        };
        let result = remove_apps(home.path(), &session, &["app-1".to_string()], "TEST").unwrap();
        assert!(result.removed.is_empty());
        assert!(!result.failed.is_empty());
        assert!(stray.exists());
    }
}
