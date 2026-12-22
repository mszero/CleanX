//! Per-application registration cleanup. None of these actions is part of the
//! default CLI or MCP file-removal authorization.
use super::{run_with_timeout, uid, AppItem, AppScanReport, RemovalReport, StartItem};
use crate::audit::{AuditLog, PHASE_FAILED, PHASE_PREPARE, PHASE_SUCCESS};
use crate::safe_fs::{self, FileIdentity, GuardedTarget};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct UninstallOptions {
    pub reset_privacy: bool,
    pub remove_startup: bool,
}

#[derive(Debug, Serialize)]
pub struct AppListing {
    #[serde(flatten)]
    pub scan: AppScanReport,
    pub login_unavailable: bool,
    pub registrations: HashMap<String, RegistrationPlan>,
}

#[derive(Debug, Default, Serialize)]
pub struct RegistrationPlan {
    privacy_id: Option<String>,
    login_paths: Vec<String>,
    agents: Vec<Agent>,
    review: Vec<String>,
    login_unavailable: bool,
}

#[derive(Debug, Serialize)]
struct Agent {
    path: String,
    label: String,
    program: String,
    identity: FileIdentity,
    digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistrationChange {
    pub action: String,
    pub target: String,
    pub success: bool,
}

#[derive(Deserialize)]
struct LoginItem {
    name: String,
    path: String,
}

const LOGIN_ITEMS: &str = include_str!("login-items.js");

pub(super) fn login_items() -> Result<Vec<StartItem>> {
    let output = run_with_timeout(
        "/usr/bin/osascript",
        &["-l", "JavaScript", "-e", LOGIN_ITEMS],
        12,
    )
    .context("读取登录项超时")?;
    ensure!(output.status.success(), "无法读取登录项");
    let values: Vec<LoginItem> = serde_json::from_slice(&output.stdout)?;
    Ok(values
        .into_iter()
        .map(|entry| StartItem {
            id: format!("login:{}:{}", entry.path, entry.name),
            name: entry.name,
            kind: "login_item".into(),
            path: entry.path,
            source: "user".into(),
            enabled: Some(true),
            description: "登录项（在系统设置 › 通用 › 登录项中管理）".into(),
        })
        .collect())
}

fn valid_identifier(id: &str) -> bool {
    id.len() <= 255
        && id.contains('.')
        && !id.to_ascii_lowercase().starts_with("com.apple.")
        && id.split('.').all(|part| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn inside_bundle(path: &Path, app: &Path) -> bool {
    path.is_absolute()
        && path.starts_with(app)
        && path.starts_with(app.join("Contents"))
        && path.as_os_str() == crate::paths::normalize_lexical(path).as_os_str()
        && path.canonicalize().is_ok_and(|real| real == path)
}

// Read once per plist, never once per app. Untrusted plists cannot select a
// service by a label prefix, shared vendor name, or arbitrary argument.
pub(super) struct LaunchFile {
    path: PathBuf,
    pub(super) label: String,
    program: Option<String>,
    owners: Vec<String>,
    identity: FileIdentity,
    digest: String,
}

impl LaunchFile {
    pub(super) fn read(path: &Path) -> Result<Self> {
        use std::io::Read;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
            .open(path)?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 1024 * 1024 && meta.nlink() == 1,
            "启动配置不是独立的常规文件"
        );
        let identity = FileIdentity::of(path)?;
        ensure!(
            identity.inode == meta.ino() && identity.device == meta.dev(),
            "启动配置已变化"
        );
        let mut data = Vec::new();
        file.take(1024 * 1024 + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() as u64 == identity.size && FileIdentity::of(path)? == identity,
            "启动配置已变化"
        );
        let plist: plist::Value = plist::from_bytes(&data)?;
        let dict = plist.as_dictionary().context("启动配置格式错误")?;
        let label = dict
            .get("Label")
            .and_then(|v| v.as_string())
            .context("缺少 Label")?
            .to_string();
        let program = match dict.get("Program") {
            Some(value) => value.as_string(),
            None => dict
                .get("ProgramArguments")
                .and_then(|v| v.as_array())
                .and_then(|args| args.first())
                .and_then(|v| v.as_string()),
        }
        .map(str::to_owned);
        let owners = match dict.get("AssociatedBundleIdentifiers") {
            None => vec![],
            Some(plist::Value::String(id)) => vec![id.clone()],
            Some(plist::Value::Array(ids)) => ids
                .iter()
                .map(|id| id.as_string().unwrap_or_default().to_owned())
                .collect(),
            _ => vec![String::new()],
        };
        Ok(Self {
            path: path.into(),
            label,
            program,
            owners,
            identity,
            digest: blake3::hash(&data).to_hex().to_string(),
        })
    }

    fn classify(&self, home: &Path, app: &AppItem, plan: &mut RegistrationPlan) {
        let id = app.bundle_id.as_deref();
        let own_program = self.program.as_deref().filter(|s| {
            let path = Path::new(s);
            inside_bundle(path, Path::new(&app.path)) && path.is_file()
        });
        let user_agent = self.path.parent() == Some(home.join("Library/LaunchAgents").as_path())
            && self.path.extension().is_some_and(|ext| ext == "plist")
            && self.identity.uid == uid()
            && self.identity.mode & 0o022 == 0
            && self
                .label
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && !self.label.starts_with("com.apple.")
            && self
                .label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && self.owners.iter().all(|owner| Some(owner.as_str()) == id);
        if let Some(program) = own_program.filter(|_| user_agent) {
            plan.agents.push(Agent {
                path: self.path.display().to_string(),
                label: self.label.clone(),
                program: program.to_owned(),
                identity: self.identity.clone(),
                digest: self.digest.clone(),
            });
        } else if own_program.is_some()
            || id.is_some_and(|id| {
                self.owners.iter().any(|owner| owner == id)
                    || self.label == id
                    || self
                        .label
                        .strip_prefix(id)
                        .is_some_and(|s| s.starts_with('.'))
            })
        {
            plan.review.push(self.path.display().to_string());
        }
    }
}

pub(super) fn listing(
    home: &Path,
    mut scan: AppScanReport,
    login_unavailable: bool,
    files: &[LaunchFile],
) -> Result<AppListing> {
    let mut counts = HashMap::new();
    for id in scan.apps.iter().filter_map(|app| app.bundle_id.as_ref()) {
        *counts.entry(id.to_ascii_lowercase()).or_insert(0usize) += 1;
    }
    let mut registrations = HashMap::new();
    for app in &mut scan.apps {
        let bundle = Path::new(&app.path);
        let mut plan = RegistrationPlan {
            privacy_id: app
                .bundle_id
                .clone()
                .filter(|id| valid_identifier(id) && counts[&id.to_ascii_lowercase()] == 1),
            login_unavailable,
            ..Default::default()
        };
        for item in scan
            .startup_items
            .iter()
            .filter(|item| item.kind == "login_item")
        {
            let path = Path::new(&item.path);
            if item.path == app.path
                || (path.starts_with(bundle.join("Contents/Library/LoginItems"))
                    && path.extension().is_some_and(|ext| ext == "app")
                    && inside_bundle(path, bundle))
            {
                plan.login_paths.push(item.path.clone());
            }
        }
        for file in files {
            file.classify(home, app, &mut plan);
        }
        for name in ["LoginItems", "LaunchAgents", "LaunchDaemons"] {
            let path = bundle.join("Contents/Library").join(name);
            if path.is_dir() {
                plan.review.push(path.display().to_string());
            }
        }
        plan.login_paths.sort();
        plan.agents.sort_by(|a, b| a.path.cmp(&b.path));
        plan.review.sort();
        // A CLI rescan must produce the exact same preview before any new
        // side effects are permitted. Include identities and plist contents.
        let manifest = serde_json::to_vec(&(&app.id, &plan))?;
        app.id = blake3::hash(&manifest).to_hex()[..32].to_string();
        registrations.insert(app.id.clone(), plan);
    }
    Ok(AppListing {
        scan,
        login_unavailable,
        registrations,
    })
}

fn reset_privacy(bundle: &GuardedTarget, id: &str) -> Result<()> {
    use std::ffi::CString;
    extern "C" {
        fn cleanx_privacy_target(path: *const libc::c_char, id: *const libc::c_char)
            -> libc::c_int;
    }
    ensure!(valid_identifier(id), "应用标识不安全");
    let path = CString::new(bundle.real.as_os_str().as_encoded_bytes())?;
    let identifier = CString::new(id)?;
    // Both NUL-terminated buffers remain alive throughout the synchronous call.
    ensure!(
        unsafe { cleanx_privacy_target(path.as_ptr(), identifier.as_ptr()) } == 1,
        "无法确认唯一安装位置、签名或退出状态，未重置权限"
    );
    safe_fs::verify_before_removal(bundle)?;
    let output = run_with_timeout("/usr/bin/tccutil", &["reset", "All", id], 15)
        .context("权限重置超时或工具不可用，请检查系统设置")?;
    ensure!(
        output.status.success(),
        "macOS 未完成权限重置，请检查「隐私与安全性」"
    );
    Ok(())
}

fn remove_login(bundle: &GuardedTarget, path: &str) -> Result<()> {
    let item = Path::new(path);
    ensure!(
        item == bundle.real
            || (item.starts_with(bundle.real.join("Contents/Library/LoginItems"))
                && item.extension().is_some_and(|ext| ext == "app")
                && inside_bundle(item, &bundle.real)),
        "登录项路径已变化"
    );
    safe_fs::verify_before_removal(bundle)?;
    let output = run_with_timeout(
        "/usr/bin/osascript",
        &["-l", "JavaScript", "-e", LOGIN_ITEMS, path],
        15,
    )
    .context("登录项处理超时，请检查系统设置")?;
    ensure!(
        output.status.success() && output.stdout == b"OK\n",
        "登录项已变化或系统拒绝访问，请检查「登录项与扩展」"
    );
    Ok(())
}

impl Agent {
    fn verify(&self, home: &Path) -> Result<GuardedTarget> {
        let path = Path::new(&self.path);
        ensure!(
            path.parent() == Some(home.join("Library/LaunchAgents").as_path()),
            "启动项超出范围"
        );
        let item = safe_fs::guard(path, home, false)?;
        ensure!(
            item.real == path
                && item.identity == self.identity
                && LaunchFile::read(path)?.digest == self.digest,
            "启动项已变化，请手动检查"
        );
        safe_fs::verify_before_removal(&item)?;
        Ok(item)
    }

    fn stop(&self, home: &Path) -> Result<()> {
        let domain = format!("gui/{}", uid());
        let service = format!("{domain}/{}", self.label);
        let query = run_with_timeout("/bin/launchctl", &["print", &service], 5)
            .context("无法查询启动项")?;
        // launchctl returns 113 for a service that isn't loaded.
        if query.status.code() == Some(113) {
            return Ok(());
        }
        let output = std::str::from_utf8(&query.stdout)?;
        let field = |key: &str| {
            output
                .lines()
                .find_map(|line| line.trim().strip_prefix(key))
        };
        ensure!(
            query.status.success()
                && field("path = ") == Some(&self.path)
                && field("program = ") == Some(&self.program),
            "运行中的启动项与配置不符，已跳过"
        );
        self.verify(home)?;
        let output = run_with_timeout("/bin/launchctl", &["bootout", &domain, &self.path], 10)
            .context("停止启动项超时")?;
        ensure!(
            output.status.success(),
            "无法停止启动项，请在系统设置中检查"
        );
        Ok(())
    }
}

// Return Err only on an audit fault. OS refusals are reported individually,
// allowing file cleanup to continue without claiming a full cleanup.
fn change(
    audit: &mut AuditLog,
    source: &str,
    report: &mut RemovalReport,
    action: &str,
    target: &str,
    perform: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    let operation = format!("{action}:{target}");
    let path = Path::new(target);
    audit.transition(source, action, PHASE_PREPARE, &operation, path, 0)?;
    let result = perform();
    let success = result.is_ok();
    report.registration_changes.push(RegistrationChange {
        action: action.into(),
        target: target.into(),
        success,
    });
    if let Err(error) = result {
        report.warnings.push(format!("{target} · {error:#}"));
    }
    audit.transition(
        source,
        action,
        if success { PHASE_SUCCESS } else { PHASE_FAILED },
        &operation,
        path,
        0,
    )?;
    Ok(success)
}

impl RegistrationPlan {
    pub(super) fn before_move(
        &self,
        options: UninstallOptions,
        bundle: &GuardedTarget,
        audit: &mut AuditLog,
        source: &str,
        report: &mut RemovalReport,
    ) -> Result<()> {
        // System Events can follow a moved alias, and tccutil needs an installed
        // bundle. Run these only after Trash preflight, while the path is valid.
        if options.remove_startup {
            if self.login_unavailable {
                report
                    .warnings
                    .push("无法读取登录项，请在「系统设置 › 通用 › 登录项与扩展」中检查".into());
            }
            for path in &self.login_paths {
                change(audit, source, report, "REMOVE_LOGIN_ITEM", path, || {
                    remove_login(bundle, path)
                })?;
            }
            for path in &self.review {
                report
                    .warnings
                    .push(format!("请手动核对后台服务或内嵌登录项：{path}"));
            }
        }
        if options.reset_privacy {
            if let Some(id) = &self.privacy_id {
                change(audit, source, report, "RESET_APP_PRIVACY", id, || {
                    reset_privacy(bundle, id)
                })?;
            } else {
                report
                    .warnings
                    .push("应用标识缺失、受保护或重复，未重置隐私权限".into());
            }
        }
        Ok(())
    }

    pub(super) fn after_move(
        &self,
        home: &Path,
        audit: &mut AuditLog,
        source: &str,
        report: &mut RemovalReport,
    ) -> Result<()> {
        for agent in &self.agents {
            if !change(
                audit,
                source,
                report,
                "UNLOAD_USER_AGENT",
                &agent.path,
                || agent.stop(home),
            )? {
                continue;
            }
            if change(
                audit,
                source,
                report,
                "TRASH_USER_AGENT",
                &agent.path,
                || safe_fs::move_guarded_to_trash(&agent.verify(home)?, home),
            )? {
                report.removed.push(agent.path.clone());
                report.reclaimed_bytes += agent.identity.size;
            }
        }
        Ok(())
    }
}
