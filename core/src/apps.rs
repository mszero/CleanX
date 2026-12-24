mod registrations;
pub use registrations::{AppListing, RegistrationChange, UninstallOptions};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::bytes_to_mb;
use crate::paths::{home_dir, normalize_lexical};
use crate::safe_fs::FileIdentity;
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
    #[serde(default, skip_serializing)]
    identity: Option<FileIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverItem {
    pub path: String,
    pub bytes: u64,
    #[serde(default, skip_serializing)]
    identity: Option<FileIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub source: String,
    /// None means the launchd override query failed or returned an unknown format.
    pub enabled: Option<bool>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemovalReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registration_changes: Vec<RegistrationChange>,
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
    Ok(scan_for_uninstall(home)?.scan)
}

pub fn scan_for_uninstall(home: &Path) -> Result<AppListing> {
    use rayon::prelude::*;

    let (mut apps, receipts, services) = std::thread::scope(|scope| -> Result<_> {
        // These queries are independent of bundle sizing. Keep the filesystem
        // traversal bounded by the same worker pool as other CleanX scans.
        let packages = scope.spawn(receipt_index);
        let services = scope.spawn(|| read_start_items(home));
        let bundles = app_roots(home)
            .into_iter()
            .filter_map(|root| fs::read_dir(root).ok())
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("app"))
            .collect::<Vec<_>>();
        let leftovers = LeftoverIndex::read(home);
        let apps = crate::pool::rayon_pool().install(|| {
            bundles
                .par_iter()
                .filter_map(|path| app_from_bundle(path))
                .map(|mut app| -> Result<_> {
                    app.leftovers = leftover_paths(home, &app, &leftovers)
                        .into_iter()
                        .filter_map(|path| probe_leftover(home, &path))
                        .filter(|item| item.bytes > 0)
                        .collect();
                    app.leftovers.sort_unstable_by(|a, b| a.path.cmp(&b.path));
                    app.id = removal_id(&app)?;
                    Ok(app)
                })
                .collect::<Result<Vec<_>>>()
        })?;
        let receipts = packages
            .join()
            .map_err(|_| anyhow::anyhow!("读取安装收据失败"))?;
        let services = services
            .join()
            .map_err(|_| anyhow::anyhow!("读取启动项失败"))??;
        Ok((apps, receipts, services))
    })?;
    let mut notes = Vec::new();
    crate::pool::rayon_pool().install(|| {
        apps.par_iter_mut().for_each(|app| {
            app.running = is_running(&app.name);
            if let Some(ids) = app.bundle_id.as_ref().and_then(|id| receipts.get(id)) {
                app.receipt_ids = ids.clone();
                app.kind = "pkg".to_string();
            }
        })
    });
    if receipts.is_empty() {
        notes.push("未读取到 pkg 收据，安装包识别可能不完整".to_string());
    }
    apps.sort_by_key(|app| std::cmp::Reverse(app.bytes));
    if services.login_unavailable {
        notes.push("登录项读取不完整，请检查系统设置中的自动化权限".into());
    }
    registrations::listing(
        home,
        AppScanReport {
            session_id: uuid::Uuid::new_v4().to_string(),
            scanned_at: crate::session::now_rfc3339(),
            apps,
            startup_items: services.startup,
            background_items: services.background,
            notes,
        },
        services.login_unavailable,
        &services.files,
    )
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
        id: String::new(),
        identity: Some(FileIdentity::of(path).ok()?),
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

// The ID changes if a later scan would move a different bundle or residual entry.
fn removal_id(app: &AppItem) -> Result<String> {
    let leftovers: Vec<_> = app
        .leftovers
        .iter()
        .map(|entry| (&entry.path, &entry.identity))
        .collect();
    let manifest = (&app.path, &app.identity, &app.bundle_id, leftovers);
    Ok(blake3::hash(&serde_json::to_vec(&manifest)?).to_hex()[..32].to_string())
}

fn read_plist(path: PathBuf) -> Option<plist::Value> {
    let data = fs::read(path).ok()?;
    plist::from_bytes::<plist::Value>(&data).ok()
}

fn receipt_index() -> std::collections::HashMap<String, Vec<String>> {
    let mut index: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let Some(output) = run_with_timeout("/usr/sbin/pkgutil", &["--pkgs"], 12) else {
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
    if packages.is_empty() {
        return index;
    }
    // Keep this blocking process queue separate from the filesystem workers.
    // Indexed collection preserves pkgutil order without a barrier every 12 IDs.
    use rayon::prelude::*;
    let query = |package: &String| {
        let info = run_with_timeout("/usr/sbin/pkgutil", &["--pkg-info", package], 6)?;
        if !info.status.success() {
            return None;
        }
        String::from_utf8_lossy(&info.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("location:"))
            .map(str::trim)
            .filter(|location| !location.is_empty())
            .map(str::to_owned)
    };
    let locations: Vec<_> = match rayon::ThreadPoolBuilder::new()
        .num_threads(packages.len().min(12))
        .build()
    {
        Ok(pool) => pool.install(|| packages.par_iter().map(query).collect()),
        Err(_) => packages.iter().map(query).collect(),
    };
    for (package, location) in packages.into_iter().zip(locations) {
        if let Some(location) = location {
            index.entry(location).or_default().push(package);
        }
    }
    index
}

fn run_with_timeout(program: &str, args: &[&str], seconds: u64) -> Option<std::process::Output> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let output = collect_output(&mut child, deadline);
    if output.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    output
}

// A descendant can keep stdout open after the command exits. Poll the only
// reader under the same deadline as the child, without a blocking thread join.
fn collect_output(
    child: &mut std::process::Child,
    deadline: std::time::Instant,
) -> Option<std::process::Output> {
    use std::io::{Error, ErrorKind, Read};
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    const LIMIT: usize = 1024 * 1024;
    let mut stdout = child.stdout.take()?;
    let mut pipe = libc::pollfd {
        fd: stdout.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut bytes = Vec::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        let timeout = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
        // SAFETY: stdout owns this descriptor and pipe is a single valid pollfd.
        match unsafe { libc::poll(&mut pipe, 1, timeout) } {
            -1 if Error::last_os_error().kind() == ErrorKind::Interrupted => continue,
            -1 => return None,
            0 => continue,
            _ => {}
        }
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) if n <= LIMIT - bytes.len() => bytes.extend_from_slice(&buffer[..n]),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            _ => return None,
        }
    }

    // EOF may also come first, for example when a command closes stdout early.
    let mut delay = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(std::process::Output {
                status,
                stdout: bytes,
                stderr: Vec::new(),
            });
        }
        let remaining = deadline.checked_duration_since(Instant::now())?;
        std::thread::sleep(delay.min(remaining));
        delay = (delay * 2).min(Duration::from_millis(20));
    }
}

// A per-scan name index only supplies candidates. Identity, containment
// and size are still checked separately by probe_leftover for every hit.
struct LeftoverIndex {
    names: HashMap<String, Vec<PathBuf>>,
    groups: Vec<(String, PathBuf)>,
}

impl LeftoverIndex {
    fn read(home: &Path) -> Self {
        let library = home.join("Library");
        let mut names: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for dir in ["Application Support", "Preferences"] {
            if let Ok(entries) = fs::read_dir(library.join(dir)) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let stem = name.to_string_lossy();
                    names
                        .entry(stem.trim_end_matches(".plist").to_owned())
                        .or_default()
                        .push(entry.path());
                }
            }
        }
        let mut groups = Vec::new();
        if let Ok(entries) = fs::read_dir(library.join("Group Containers")) {
            for entry in entries.flatten() {
                groups.push((
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                ));
            }
            groups.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        Self { names, groups }
    }
}

fn leftover_paths(home: &Path, app: &AppItem, index: &LeftoverIndex) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let support = home.join("Library/Application Support");
    let caches = home.join("Library/Caches");
    let prefs = home.join("Library/Preferences");
    let containers = home.join("Library/Containers");
    let saved_state = home.join("Library/Saved Application State");
    let logs = home.join("Library/Logs");

    let safe_name = valid_component(&app.name);
    if let Some(bundle) = app
        .bundle_id
        .as_deref()
        .filter(|bundle| valid_component(bundle))
    {
        let candidates = [
            caches.join(bundle),
            prefs.join(format!("{bundle}.plist")),
            containers.join(bundle),
            saved_state.join(format!("{bundle}.savedState")),
            support.join(bundle),
        ];
        for candidate in candidates {
            if candidate.exists() {
                paths.push(candidate);
            }
        }
        let start = index
            .groups
            .partition_point(|(name, _)| name.as_str() < bundle);
        for (name, path) in &index.groups[start..] {
            let Some(suffix) = name.strip_prefix(bundle) else {
                break;
            };
            if suffix.is_empty() || suffix.starts_with('.') {
                paths.push(path.clone());
            }
        }
    }
    if !safe_name {
        return paths;
    }
    let log = logs.join(&app.name);
    if app.bundle_id.is_some() && log.exists() {
        paths.push(log);
    }
    if let Some(matches) = index.names.get(&app.name) {
        paths.extend(
            matches
                .iter()
                .filter(|p| **p != Path::new(&app.path))
                .cloned(),
        );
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

fn valid_component(value: &str) -> bool {
    let mut components = Path::new(value).components();
    matches!(components.next(), Some(std::path::Component::Normal(name)) if name == value)
        && components.next().is_none()
        && !value.as_bytes().contains(&0)
}

fn guard_leftover(home: &Path, path: &Path) -> Result<crate::safe_fs::GuardedTarget> {
    let item = crate::safe_fs::guard(path, home, false)?;
    let relative = item.lexical.strip_prefix(normalize_lexical(home))?;
    let real_home = home.canonicalize()?;
    let library = real_home.join("Library");
    anyhow::ensure!(
        item.real == real_home.join(relative)
            && item.real.parent().is_some_and(|parent| [
                "Application Support",
                "Caches",
                "Preferences",
                "Containers",
                "Group Containers",
                "Saved Application State",
                "Logs",
            ]
            .iter()
            .any(|name| parent == library.join(name))),
        "残留文件不在允许的目录内: {}",
        path.display()
    );
    Ok(item)
}

fn probe_leftover(home: &Path, path: &Path) -> Option<LeftoverItem> {
    let item = guard_leftover(home, path).ok()?;
    Some(LeftoverItem {
        path: item.lexical.to_str()?.to_string(),
        bytes: item.size_bytes,
        identity: Some(item.identity),
    })
}

fn is_running(name: &str) -> bool {
    let Ok(output) = Command::new("pgrep").args(["-x", name]).output() else {
        return false;
    };
    output.status.success()
}

pub fn start_items(home: &Path) -> Result<(Vec<StartItem>, Vec<StartItem>)> {
    let snapshot = read_start_items(home)?;
    Ok((snapshot.startup, snapshot.background))
}

#[derive(Serialize)]
pub struct StartupSnapshot {
    pub startup: Vec<StartItem>,
    pub background: Vec<StartItem>,
    pub login_unavailable: bool,
    #[serde(skip)]
    files: Vec<registrations::LaunchFile>,
}

pub fn read_start_items(home: &Path) -> Result<StartupSnapshot> {
    let mut files = Vec::new();
    let mut startup = Vec::new();
    let mut background = Vec::new();
    let disabled_agents = disabled_labels(&format!("gui/{}", uid()));
    let disabled_daemons = disabled_labels("system");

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
            let label = if let Ok(file) = registrations::LaunchFile::read(&path) {
                let label = file.label.clone();
                files.push(file);
                label
            } else {
                path.file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("LaunchAgent")
                    .to_string()
            };
            let is_daemon = root == Path::new("/Library/LaunchDaemons");
            let overrides = if is_daemon {
                &disabled_daemons
            } else {
                &disabled_agents
            };
            let enabled = overrides.as_ref().map(|labels| !labels.contains(&label));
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
                enabled,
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

    let login = registrations::login_items();
    let login_unavailable = login
        .as_ref()
        .map_or(true, |items| items.iter().any(|item| item.path.is_empty()));
    startup.extend(login.unwrap_or_default());

    let mut seen = HashSet::new();
    startup.retain(|item| seen.insert(item.id.clone()));
    background.retain(|item| seen.insert(item.id.clone()));
    Ok(StartupSnapshot {
        startup,
        background,
        login_unavailable,
        files,
    })
}

fn disabled_labels(domain: &str) -> Option<HashSet<String>> {
    let output = run_with_timeout("/bin/launchctl", &["print-disabled", domain], 5)?;
    if !output.status.success() {
        return None;
    }
    parse_disabled_labels(std::str::from_utf8(&output.stdout).ok()?)
}

// Only a complete override table can establish that a label is absent.
fn parse_disabled_labels(output: &str) -> Option<HashSet<String>> {
    let (header, table) = output.trim().split_once('{')?;
    if !header.trim().is_empty() && header.trim() != "disabled services =" {
        return None;
    }
    let mut disabled = HashSet::new();
    for line in table.strip_suffix('}')?.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        let (label, state) = line.rsplit_once("=>")?;
        let label = label.trim().trim_matches('"');
        if label.is_empty() {
            return None;
        }
        match state.trim().trim_end_matches([',', ';']) {
            "disabled" | "true" | "1" => {
                disabled.insert(label.to_owned());
            }
            "enabled" | "false" | "0" => {}
            _ => return None,
        }
    }
    Some(disabled)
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
    remove_inner(home, session, ids, source, None)
}

pub fn uninstall(home: &Path, ids: &[String], options: UninstallOptions) -> Result<RemovalReport> {
    let listing = scan_for_uninstall(home)?;
    let extra = (options.reset_privacy || options.remove_startup)
        .then_some((&listing.registrations, options));
    remove_inner(home, &listing.scan, ids, "CLI", extra)
}

fn preflight_registrations(home: &Path, bundle: &crate::safe_fs::GuardedTarget) -> Result<()> {
    use crate::safe_fs;
    use std::os::fd::RawFd;
    anyhow::ensure!(
        uid() != 0 && uid() == unsafe { libc::geteuid() },
        "附加清理仅支持当前普通用户"
    );
    anyhow::ensure!(bundle.real == bundle.lexical, "应用路径不是原始路径");
    safe_fs::verify_before_removal(bundle)?;
    let trash = safe_fs::trash_dir_for(&bundle.real, home)?;
    let parent = safe_fs::ParentDir::open(&bundle.real)?;
    let dest = safe_fs::ParentDir::open_trash(&trash)?;
    let writable =
        |fd: RawFd| unsafe { libc::faccessat(fd, c".".as_ptr(), libc::W_OK | libc::X_OK, 0) == 0 };
    anyhow::ensure!(
        writable(parent.raw()) && writable(dest.raw()),
        "应用目录或废纸篓不可写"
    );
    Ok(())
}

fn remove_inner(
    home: &Path,
    session: &AppScanReport,
    ids: &[String],
    source: &str,
    extra: Option<(
        &HashMap<String, registrations::RegistrationPlan>,
        UninstallOptions,
    )>,
) -> Result<RemovalReport> {
    use crate::audit::{AuditLog, PHASE_FAILED, PHASE_PREPARE, PHASE_SUCCESS};
    use crate::safe_fs;

    let mut audit = AuditLog::open(home)?;
    let mut report = RemovalReport::default();
    let mut seen = HashSet::new();
    for id in ids.iter().filter(|id| seen.insert(*id)) {
        if report.audit_broken {
            report.failed.push(RemovalFailure {
                path: String::new(),
                reason: "审计日志不可写，已停止卸载".to_string(),
            });
            continue;
        }
        let Some(app) = session.apps.iter().find(|app| &app.id == id) else {
            report.failed.push(RemovalFailure {
                path: String::new(),
                reason: "应用、残留或启动项已变化，请重新扫描后确认".to_string(),
            });
            continue;
        };
        if app.running {
            report.failed.push(RemovalFailure {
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
                report.failed.push(RemovalFailure {
                    path: app.path.clone(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        let home_apps = home.canonicalize()?.join("Applications");
        let parent_ok = bundle.real.parent().is_some_and(|parent| {
            parent == Path::new("/Applications")
                || parent == Path::new("/Applications/Utilities")
                || parent == home_apps
        });
        if !parent_ok
            || bundle.lexical.extension().is_none_or(|ext| ext != "app")
            || app.identity.as_ref() != Some(&bundle.identity)
        {
            report.failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: "应用位置或身份与扫描结果不符，请重新扫描".to_string(),
            });
            continue;
        }

        let plan = extra.and_then(|(plans, options)| plans.get(id).map(|plan| (plan, options)));
        if let Some((plan, options)) = plan {
            if let Err(error) = preflight_registrations(home, &bundle) {
                report.failed.push(RemovalFailure {
                    path: app.path.clone(),
                    reason: format!("卸载预检未通过：{error:#}"),
                });
                continue;
            }
            if let Err(error) = plan.before_move(options, &bundle, &mut audit, source, &mut report)
            {
                report.audit_broken = true;
                report.failed.push(RemovalFailure {
                    path: app.path.clone(),
                    reason: format!("附加清理审计失败，卸载已停止：{error:#}"),
                });
                continue;
            }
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
            report.audit_broken = true;
            report.failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: format!("审计写入失败，已熔断: {error}"),
            });
            continue;
        }

        let result = safe_fs::move_guarded_to_trash(&bundle, home);
        if result.is_err() && plan.is_some() {
            report.warnings.push(
                "应用未移入废纸篓。已完成的权限和登录项变更无法自动回滚，请检查系统设置。".into(),
            );
        }
        let phase = if result.is_ok() {
            PHASE_SUCCESS
        } else {
            PHASE_FAILED
        };
        if let Err(error) = audit.transition(
            source,
            "UNINSTALL_APP",
            phase,
            &operation,
            Path::new(&app.path),
            bundle.size_bytes,
        ) {
            report.audit_broken = true;
            report.warnings.push(format!(
                "卸载审计写入失败（{phase}），后续操作已停止: {error:#}"
            ));
        }
        if let Err(error) = result {
            report.failed.push(RemovalFailure {
                path: app.path.clone(),
                reason: format!("{error:#}"),
            });
            continue;
        }
        report.removed.push(app.path.clone());
        report.reclaimed_bytes += bundle.size_bytes;
        if report.audit_broken {
            continue;
        }

        if let Some((plan, options)) = plan {
            if options.remove_startup {
                if let Err(error) = plan.after_move(home, &mut audit, source, &mut report) {
                    report.audit_broken = true;
                    report
                        .warnings
                        .push(format!("启动项审计失败，后续操作已停止：{error:#}"));
                    continue;
                }
            }
        }

        for leftover in &app.leftovers {
            let path = Path::new(&leftover.path);
            let item = match guard_leftover(home, path).and_then(|item| {
                anyhow::ensure!(
                    leftover.identity.as_ref() == Some(&item.identity),
                    "残留文件身份与扫描结果不符，请重新扫描"
                );
                Ok(item)
            }) {
                Ok(item) => item,
                Err(error) => {
                    report.failed.push(RemovalFailure {
                        path: leftover.path.clone(),
                        reason: format!("{error:#}"),
                    });
                    continue;
                }
            };
            let op = format!("leftover:{}", leftover.path);
            if let Err(error) = audit.transition(
                source,
                "UNINSTALL_LEFTOVER",
                PHASE_PREPARE,
                &op,
                path,
                item.size_bytes,
            ) {
                report.audit_broken = true;
                report
                    .warnings
                    .push(format!("残留清理审计写入失败，后续操作已停止: {error:#}"));
                break;
            }
            let result = safe_fs::move_guarded_to_trash(&item, home);
            let phase = if result.is_ok() {
                PHASE_SUCCESS
            } else {
                PHASE_FAILED
            };
            if let Err(error) = audit.transition(
                source,
                "UNINSTALL_LEFTOVER",
                phase,
                &op,
                path,
                item.size_bytes,
            ) {
                report.audit_broken = true;
                report.warnings.push(format!(
                    "残留清理审计写入失败（{phase}），后续操作已停止: {error:#}"
                ));
            }
            match result {
                Ok(()) => {
                    report.removed.push(leftover.path.clone());
                    report.reclaimed_bytes += item.size_bytes;
                }
                Err(error) => report.failed.push(RemovalFailure {
                    path: leftover.path.clone(),
                    reason: format!("{error:#}"),
                }),
            }
            if report.audit_broken {
                break;
            }
        }
    }
    report.reclaimed_mb = bytes_to_mb(report.reclaimed_bytes);
    Ok(report)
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
        registration_changes: Vec::new(),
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
        registration_changes: Vec::new(),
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
    if item.enabled.is_none() {
        anyhow::bail!("无法确认启动项状态，请先重新读取");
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
            identity: None,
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
        let index = LeftoverIndex::read(home.path());
        let leftovers: Vec<String> = leftover_paths(home.path(), &app, &index)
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
        let index = LeftoverIndex::read(home.path());
        let leftovers: Vec<String> = leftover_paths(home.path(), &app, &index)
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
    fn residual_metadata_must_be_a_single_component() {
        for value in ["", ".", "..", "../other", "/absolute", "name/"] {
            assert!(!valid_component(value));
        }
        assert!(valid_component("My App"));
    }

    #[test]
    fn changing_a_residual_object_changes_the_reviewed_application_id() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("Library/Caches/com.example.app");
        write(&path, b"old");
        let mut app = app_with(Some("com.example.app"), "Example");
        app.leftovers = vec![probe_leftover(home.path(), &path).unwrap()];
        let reviewed = removal_id(&app).unwrap();
        fs::rename(&path, path.with_extension("old")).unwrap();
        write(&path, b"new");
        app.leftovers = vec![probe_leftover(home.path(), &path).unwrap()];
        assert_ne!(reviewed, removal_id(&app).unwrap());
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
