use std::io::{self, BufRead, Write};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use cleanx_core::approval::{self, Operation};
use cleanx_core::{
    audit, human_size, move_to_trash_in, paths, run_full_scan, validate_target, Category,
    CleanMode, Ruleset, ScanSession, Scope, Settings, ThresholdUnit,
};

const PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "cleanx";
fn server_version() -> &'static str {
    crate::cleanx_version()
}

#[derive(Debug, Deserialize)]
struct Request {
    #[serde(default)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: i64,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

struct Server {
    initialized: bool,
    session: Option<ScanSession>,
}

pub fn serve() -> Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout());
    let mut server = Server {
        initialized: false,
        session: None,
    };

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(trimmed) {
            Ok(request) => server.handle(request),
            Err(error) => Some((
                Value::Null,
                Err(response_error(
                    -32700,
                    format!("无法解析请求: {error}"),
                    None,
                )),
            )),
        };
        if let Some((id, payload)) = response {
            let envelope = match payload {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
            };
            let serialized = serde_json::to_string(&envelope)?;
            stdout.write_all(serialized.as_bytes())?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn response_error(code: i64, message: String, data: Option<Value>) -> ErrorBody {
    ErrorBody {
        code,
        message,
        data,
    }
}

impl Server {
    fn handle(&mut self, request: Request) -> Option<(Value, Result<Value, ErrorBody>)> {
        let id = request.id.clone().unwrap_or(Value::Null);
        let params = request.params.unwrap_or(Value::Null);

        if request.jsonrpc.as_deref() != Some("2.0") {
            return Some((
                id,
                Err(response_error(
                    -32600,
                    "仅支持 JSON-RPC 2.0".to_string(),
                    None,
                )),
            ));
        }

        match request.method.as_str() {
            "initialize" => {
                self.initialized = true;
                if let Ok(home) = home() {
                    self.session = ScanSession::load(&home).ok().flatten();
                }
                Some((
                    id,
                    Ok(json!({
                        "protocolVersion": PROTOCOL_VERSION,
                        "capabilities": { "tools": { "listChanged": false } },
                        "serverInfo": { "name": SERVER_NAME, "version": server_version() },
                        "instructions": "本工具只能将文件移至 macOS 废纸篓。只读工具可直接调用；有副作用的工具（清理、卸载、去重、启动项、修改策略、自动清理）必须携带用户在本机生成的 approval_token，令牌单次有效、约 120 秒过期、只覆盖指定目标。调用 move_items_to_trash 前必须先 scan_dev_storage 并只传入本次扫描的 item_id。"
                    })),
                ))
            }
            "notifications/initialized" | "initialized" | "notifications/cancelled" => None,
            "ping" => Some((id, Ok(json!({})))),
            "tools/list" => Some((id, Ok(json!({ "tools": tool_definitions() })))),
            "tools/call" => Some((id, self.call_tool(&params))),
            "shutdown" => Some((id, Ok(Value::Null))),
            other => Some((
                id,
                Err(response_error(-32601, format!("未知方法: {other}"), None)),
            )),
        }
    }

    fn call_tool(&mut self, params: &Value) -> Result<Value, ErrorBody> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| response_error(-32602, "缺少工具名称".to_string(), None))?;
        let arguments = params.get("arguments").cloned().unwrap_or(json!({}));

        let outcome = match name {
            "scan_dev_storage" => self.scan_dev_storage(&arguments),
            "analyze_project_bloat" => self.analyze_project_bloat(&arguments),
            "move_items_to_trash" => self.move_items_to_trash(&arguments),
            "deduplicate_ai_models" => self.deduplicate_ai_models(&arguments),
            "get_audit_log" => self.get_audit_log(&arguments),
            "get_settings" => self.get_settings(),
            "update_settings" => self.update_settings(&arguments),
            "run_auto_clean" => self.run_auto_clean(&arguments),
            "analyze_storage" => self.analyze_storage(),
            "list_apps" => self.list_apps(),
            "uninstall_apps" => self.uninstall_apps(&arguments),
            "manage_startup_items" => self.manage_startup_items(&arguments),
            other => Err(response_error(-32602, format!("未知工具: {other}"), None)),
        };

        outcome.map(|result| {
            json!({
                "content": [ { "type": "text", "text": serde_json::to_string_pretty(&result).unwrap_or_default() } ],
                "structuredContent": result,
                "isError": false
            })
        })
    }

    fn scan_dev_storage(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let scope_raw = arguments
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("all");
        let scope = Scope::parse(scope_raw).ok_or_else(|| {
            response_error(
                -32602,
                "scope 仅支持 all / global / projects".to_string(),
                None,
            )
        })?;
        let roots = arguments
            .get("roots")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(std::path::PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        match run_full_scan(scope, &roots) {
            Ok(report) => {
                self.session = Some(ScanSession::from_report(&report));
                Ok(json!({
                    "session_id": report.session_id,
                    "total_mb": report.total_mb,
                    "total_human": human_size(report.total_bytes),
                    "default_selected_human": human_size(report.default_selected_bytes),
                    "items": report.items.iter().map(|item| json!({
                        "id": item.id,
                        "rule_id": item.rule_id,
                        "name": item.name,
                        "path": item.path,
                        "size_mb": item.size_mb,
                        "size_human": human_size(item.size_bytes),
                        "risk_level": item.risk_level.label(),
                        "description": item.description,
                        "rebuild_hint": item.rebuild_hint,
                        "age_days": item.age_days,
                        "default_selected": item.default_selected,
                        "category": item.category.label(),
                    })).collect::<Vec<_>>(),
                    "warnings": report.warnings,
                }))
            }
            Err(error) => Err(response_error(-32603, format!("扫描失败: {error}"), None)),
        }
    }

    fn analyze_project_bloat(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let raw = arguments
            .get("directory")
            .and_then(Value::as_str)
            .ok_or_else(|| response_error(-32602, "缺少 directory 参数".to_string(), None))?;
        let home = home().map_err(internal)?;
        let directory = if raw == "~" {
            home.clone()
        } else if let Some(rest) = raw.strip_prefix("~/") {
            home.join(rest)
        } else {
            std::path::PathBuf::from(raw)
        };
        let canonical = directory
            .canonicalize()
            .map_err(|error| response_error(-32602, format!("目录不可访问: {error}"), None))?;
        let real_home = home.canonicalize().unwrap_or(home.clone());
        if !cleanx_core::paths::is_within(&canonical, &real_home) {
            return Err(response_error(
                -32602,
                "仅允许分析用户主目录内的项目".to_string(),
                None,
            ));
        }
        match run_full_scan(Scope::Projects, std::slice::from_ref(&canonical)) {
            Ok(report) => {
                self.session = Some(ScanSession::from_report(&report));
                Ok(json!({
                    "session_id": report.session_id,
                    "directory": canonical.display().to_string(),
                    "total_mb": report.total_mb,
                    "items": report.items.iter().map(|item| json!({
                        "id": item.id,
                        "path": item.path,
                        "size_mb": item.size_mb,
                        "age_days": item.age_days,
                        "risk_level": item.risk_level.label(),
                        "rebuild_hint": item.rebuild_hint,
                        "default_selected": item.default_selected,
                    })).collect::<Vec<_>>(),
                }))
            }
            Err(error) => Err(internal(error)),
        }
    }

    fn move_items_to_trash(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let session_id = arguments
            .get("session_id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                response_error(
                    -32602,
                    "缺少 session_id，请先调用 scan_dev_storage".to_string(),
                    None,
                )
            })?;
        let ids: Vec<String> = arguments
            .get("item_ids")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|value| value.to_string())
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            return Err(response_error(
                -32602,
                "item_ids 不能为空".to_string(),
                None,
            ));
        }

        let home = home().map_err(internal)?;
        if !session_matches(&self.session, session_id) {
            let session = ScanSession::require(&home, Some(session_id)).map_err(|error| {
                response_error(-32602, format!("扫描会话无效或已过期: {error}"), None)
            })?;
            self.session = Some(session);
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| response_error(-32602, "扫描会话不可用".to_string(), None))?;
        // Approval is checked before any content validation: a caller without a
        // token must be told to ask for approval, not sent off to change its item
        // identifiers because the safety check happened to fail first.
        require_approval(&home, arguments, Operation::Trash, &ids)?;

        let ruleset = Ruleset::embedded().map_err(internal)?;
        let mut rejected = Vec::new();
        for id in &ids {
            let Some(item) = session.item(id) else {
                rejected.push(json!({ "id": id, "reason": "该标识不在本次扫描结果中" }));
                continue;
            };
            if let Err(error) = validate_target(item, session, &home, &ruleset) {
                rejected.push(json!({ "id": id, "reason": error.to_string() }));
            }
        }
        if !rejected.is_empty() && rejected.len() == ids.len() {
            return Err(response_error(
                -32602,
                "所有项目均未通过安全校验，未执行任何操作".to_string(),
                Some(json!({ "rejected": rejected })),
            ));
        }

        let source = "MCP_AGENT";
        match move_to_trash_in(&home, session_id, &ids, source) {
            Ok(result) => {
                let moved_ids: std::collections::HashSet<&str> =
                    result.moved.iter().map(|item| item.id.as_str()).collect();
                if let Some(session) = self.session.as_mut() {
                    session
                        .items
                        .retain(|item| !moved_ids.contains(item.id.as_str()));
                    let _ = session.save(&home);
                }
                Ok(json!({
                    "moved": result.moved.iter().map(|item| json!({
                        "id": item.id,
                        "path": item.path,
                        "size_human": human_size(item.size_bytes),
                    })).collect::<Vec<_>>(),
                    "failed": result.failed.iter().map(|item| json!({
                        "id": item.id,
                        "path": item.path,
                        "reason": item.reason,
                    })).collect::<Vec<_>>(),
                    "reclaimed_mb": result.reclaimed_mb,
                    "trash_mb": result.trash_mb,
                    "undo_hint": result.undo_hint,
                    "audit_broken": result.audit_broken,
                    "warnings": result.warnings,
                    "audit_log": audit::audit_path(&home).display().to_string(),
                }))
            }
            Err(error) => Err(internal(error)),
        }
    }

    fn deduplicate_ai_models(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let ruleset = Ruleset::embedded().map_err(internal)?;
        let dirs: Vec<std::path::PathBuf> = match arguments.get("dirs") {
            Some(Value::Array(values)) => values
                .iter()
                .filter_map(Value::as_str)
                .map(std::path::PathBuf::from)
                .collect(),
            _ => ruleset.model_paths(&home),
        };
        let dry_run = arguments
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let min_mb = arguments
            .get("min_mb")
            .and_then(Value::as_u64)
            .unwrap_or(500);
        if min_mb == 0 || min_mb > 1_000_000 {
            return Err(response_error(
                -32602,
                "min_mb 必须在 1 到 1,000,000 之间".to_string(),
                None,
            ));
        }
        let min_bytes = min_mb.saturating_mul(1_048_576).max(1);
        if !dry_run {
            // Only directories that actually exist can produce work, so approval is
            // bound to those rather than to every configured default path.
            let targets: Vec<String> = dirs
                .iter()
                .filter(|dir| dir.is_dir())
                .map(|dir| dir.display().to_string())
                .collect();
            let scope = format!("min_mb={min_bytes}");
            require_approval_with_scope(
                &home,
                arguments,
                Operation::Dedup,
                &targets,
                Some(&scope),
            )?;
        }
        match cleanx_core::deduplicate_models_apfs_with_threshold(
            &dirs,
            dry_run,
            "MCP_AGENT",
            min_bytes,
        ) {
            Ok(report) => Ok(json!({
                "dry_run": report.dry_run,
                "scanned_files": report.scanned_files,
                "candidate_groups": report.candidate_groups,
                "duplicate_files": report.duplicate_files,
                "reclaimed_mb": report.reclaimed_mb,
                "actions": report.actions.iter().map(|action| json!({
                    "master": action.master_path,
                    "target": action.target_path,
                    "size_mb": action.size_bytes / 1_048_576,
                })).collect::<Vec<_>>(),
                "failed": report.failed,
                "reference_mb": report.reference_mb,
                "warnings": report.warnings,
            })),
            Err(error) => Err(internal(error)),
        }
    }

    fn get_settings(&mut self) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let settings = Settings::load(&home).map_err(internal)?;
        Ok(json!({
            "settings": settings,
            "summary": settings.description(),
            "settings_path": Settings::path(&home).display().to_string(),
        }))
    }

    fn update_settings(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        // Binding only the literal "settings" let an approved call change any
        // category or field. The scope records exactly what is being changed.
        let scope = settings_scope(arguments);
        require_approval_with_scope(
            &home,
            arguments,
            Operation::Settings,
            &["settings".to_string()],
            Some(&scope),
        )?;
        let mut settings = Settings::load(&home).map_err(internal)?;
        if let Some(category) = arguments.get("category").and_then(Value::as_str) {
            let category = match category {
                "dev" | "dev_tools" | "devtools" => Category::DevTools,
                "ai" => Category::Ai,
                "projects" | "project" => Category::Projects,
                other => return Err(response_error(-32602, format!("未知分类 {other}"), None)),
            };
            let policy = settings.policy_mut(category);
            if let Some(mode) = arguments.get("mode").and_then(Value::as_str) {
                policy.mode = match mode {
                    "off" => CleanMode::Off,
                    "notify" => CleanMode::Notify,
                    "auto" => CleanMode::Auto,
                    other => return Err(response_error(-32602, format!("未知模式 {other}"), None)),
                };
            }
            if let Some(value) = arguments.get("threshold_value").and_then(Value::as_u64) {
                if value == 0 || value > 3650 {
                    return Err(response_error(
                        -32602,
                        "threshold_value 必须在 1 到 3650 之间".to_string(),
                        None,
                    ));
                }
                policy.threshold_value = value as u32;
            }
            if let Some(unit) = arguments.get("threshold_unit").and_then(Value::as_str) {
                policy.threshold_unit = match unit {
                    "days" => ThresholdUnit::Days,
                    "months" => ThresholdUnit::Months,
                    other => return Err(response_error(-32602, format!("未知单位 {other}"), None)),
                };
            }
            if let Some(value) = arguments.get("min_size_mb").and_then(Value::as_u64) {
                if value > 1_000_000 {
                    return Err(response_error(
                        -32602,
                        "min_size_mb 不能超过 1,000,000".to_string(),
                        None,
                    ));
                }
                policy.min_size_mb = value;
            }
        }
        if let Some(roots) = arguments.get("scan_roots").and_then(Value::as_array) {
            settings.scan_roots = roots
                .iter()
                .filter_map(Value::as_str)
                .map(|value| value.to_string())
                .collect();
        }
        settings.save(&home).map_err(internal)?;
        Ok(json!({ "settings": settings, "summary": settings.description() }))
    }

    fn run_auto_clean(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let settings = Settings::load(&home).map_err(internal)?;
        let dry_run = arguments
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let roots: Vec<std::path::PathBuf> = settings
            .scan_roots
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        let report = run_full_scan(Scope::All, &roots).map_err(internal)?;
        let ids = cleanx_core::settings::auto_trash(&settings, &report.items);
        let candidates: Vec<Value> = report
            .items
            .iter()
            .filter(|item| ids.contains(&item.id))
            .map(|item| {
                json!({
                    "id": item.id,
                    "path": item.path,
                    "rule_id": item.rule_id,
                    "size_human": human_size(item.size_bytes),
                    "age_days": item.age_days,
                })
            })
            .collect();
        if dry_run {
            return Ok(json!({
                "dry_run": true,
                "session_id": report.session_id,
                "candidates": candidates,
            }));
        }
        // Approval is checked before the empty-candidate shortcut so that an
        // unauthorised caller always gets the same rejection.
        require_approval(&home, arguments, Operation::AutoClean, &ids)
            .map_err(|error| response_error(error.code, error.message, error.data))?;
        if ids.is_empty() {
            return Ok(json!({
                "dry_run": false,
                "session_id": report.session_id,
                "moved": [],
                "failed": [],
                "warnings": ["没有命中的清理项"],
            }));
        }
        let result =
            move_to_trash_in(&home, &report.session_id, &ids, "MCP_AUTO").map_err(internal)?;
        Ok(json!({
            "dry_run": false,
            "moved": result.moved.iter().map(|item| json!({
                "id": item.id,
                "path": item.path,
                "size_human": human_size(item.size_bytes),
            })).collect::<Vec<_>>(),
            "failed": result.failed,
            "undo_hint": result.undo_hint,
            "audit_broken": result.audit_broken,
            "warnings": result.warnings,
        }))
    }

    fn analyze_storage(&mut self) -> Result<Value, ErrorBody> {
        let overview = cleanx_core::storage::overview().map_err(internal)?;
        Ok(json!({
            "physical_human": human_size(overview.physical_bytes),
            "used_human": human_size(overview.physical_bytes.saturating_sub(overview.free_bytes)),
            "free_human": human_size(overview.free_bytes),
            "system_human": human_size(overview.system_bytes),
            "data_human": human_size(overview.data_bytes),
            "disks": overview.disks.iter().map(|disk| json!({
                "id": disk.disk_id,
                "name": disk.volume_name,
                "size_human": human_size(disk.size_bytes),
                "free_human": human_size(disk.free_bytes),
                "removable": disk.removable,
                "partitions": disk.partitions.iter().map(|partition| json!({
                    "id": partition.device_id,
                    "content": partition.content,
                    "size_human": human_size(partition.size_bytes),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "containers": overview.containers.iter().map(|container| json!({
                "id": container.container_id,
                "used_human": human_size(container.used_bytes),
                "capacity_human": human_size(container.capacity_bytes),
                "free_human": human_size(container.free_bytes),
                "volumes": container.volumes.iter().map(|volume| json!({
                    "name": volume.name,
                    "mount": volume.mount_point,
                    "used_human": human_size(volume.used_bytes),
                    "boot": volume.is_boot,
                    "data": volume.is_data,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }))
    }

    fn list_apps(&mut self) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let report = cleanx_core::apps::scan_home(&home).map_err(internal)?;
        Ok(json!({
            "session_id": report.session_id,
            "apps": report.apps.iter().map(|app| json!({
                "id": app.id,
                "name": app.name,
                "path": app.path,
                "kind": app.kind,
                "size_human": human_size(app.bytes),
                "version": app.version,
                "running": app.running,
                "leftover_count": app.leftovers.len(),
                "leftover_human": human_size(app.leftovers.iter().map(|item| item.bytes).sum()),
                "pkg_receipts": app.receipt_ids,
            })).collect::<Vec<_>>(),
            "startup": report.startup_items,
            "background": report.background_items,
        }))
    }

    fn uninstall_apps(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let ids: Vec<String> = arguments
            .get("app_ids")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            return Err(response_error(-32602, "app_ids 不能为空".to_string(), None));
        }
        let dry_run = arguments
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        // App removal also deletes the app's leftover files, so the approval must
        // cover every path that will actually be touched -- not just the app IDs.
        let scan = cleanx_core::apps::scan_home(&home).map_err(internal)?;
        if !dry_run {
            let mut targets = ids.clone();
            for app in scan.apps.iter().filter(|app| ids.contains(&app.id)) {
                for leftover in &app.leftovers {
                    if !targets.contains(&leftover.path) {
                        targets.push(leftover.path.clone());
                    }
                }
            }
            let scope = format!("leftovers={}", targets.len() - ids.len());
            require_approval_with_scope(
                &home,
                arguments,
                Operation::Uninstall,
                &targets,
                Some(&scope),
            )?;
        }
        let session = scan;
        let dry_run = arguments
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if dry_run {
            let selected: Vec<Value> = session
                .apps
                .iter()
                .filter(|app| ids.contains(&app.id))
                .map(|app| {
                    json!({
                        "id": app.id,
                        "name": app.name,
                        "path": app.path,
                        "size_human": human_size(app.bytes),
                        "leftovers": app.leftovers,
                    })
                })
                .collect();
            return Ok(json!({ "dry_run": true, "apps": selected }));
        }
        let report =
            cleanx_core::apps::remove_apps(&home, &session, &ids, "MCP_AGENT").map_err(internal)?;
        Ok(json!({
            "dry_run": false,
            "removed": report.removed,
            "failed": report.failed,
            "reclaimed_human": human_size(report.reclaimed_bytes),
        }))
    }

    fn manage_startup_items(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let Some(item_id) = arguments.get("item_id").and_then(Value::as_str) else {
            let report = cleanx_core::apps::scan_home(&home).map_err(internal)?;
            return Ok(json!({
                "startup": report.startup_items,
                "background": report.background_items,
            }));
        };
        let enabled = arguments
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let scope = format!("enabled={enabled}");
        require_approval_with_scope(
            &home,
            arguments,
            Operation::Startup,
            &[item_id.to_string()],
            Some(&scope),
        )?;
        let message = cleanx_core::apps::set_startup_enabled(&home, item_id, enabled, "MCP_AGENT")
            .map_err(internal)?;
        Ok(json!({ "message": message, "item_id": item_id, "enabled": enabled }))
    }

    fn get_audit_log(&mut self, arguments: &Value) -> Result<Value, ErrorBody> {
        let home = home().map_err(internal)?;
        let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
        match audit::read_audit(&home, limit) {
            Ok(entries) => Ok(json!({ "entries": entries })),
            Err(error) => Err(internal(error)),
        }
    }
}

/// Canonical description of what a settings call will change.
///
/// Sorted so the same request always produces the same string, and the CLI's
/// `--scope-detail` can reproduce it when issuing a token.
fn settings_scope(arguments: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(category) = arguments.get("category").and_then(Value::as_str) {
        parts.push(format!("category={category}"));
    }
    if let Some(mode) = arguments.get("mode").and_then(Value::as_str) {
        parts.push(format!("mode={mode}"));
    }
    if let Some(value) = arguments.get("threshold_value").and_then(Value::as_u64) {
        parts.push(format!("threshold_value={value}"));
    }
    if let Some(unit) = arguments.get("threshold_unit").and_then(Value::as_str) {
        parts.push(format!("threshold_unit={unit}"));
    }
    if let Some(value) = arguments.get("min_size_mb").and_then(Value::as_u64) {
        parts.push(format!("min_size_mb={value}"));
    }
    if let Some(roots) = arguments.get("scan_roots").and_then(Value::as_array) {
        let joined = roots
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(",");
        parts.push(format!("scan_roots={joined}"));
    }
    parts.sort();
    if parts.is_empty() {
        "无变更".to_string()
    } else {
        parts.join(";")
    }
}

fn require_approval(
    home: &std::path::Path,
    arguments: &Value,
    operation: Operation,
    targets: &[String],
) -> Result<(), ErrorBody> {
    require_approval_with_scope(home, arguments, operation, targets, None)
}

fn require_approval_with_scope(
    home: &std::path::Path,
    arguments: &Value,
    operation: Operation,
    targets: &[String],
    scope: Option<&str>,
) -> Result<(), ErrorBody> {
    let Some(token) = arguments.get("approval_token").and_then(Value::as_str) else {
        return Err(response_error(
            -32602,
            format!(
                "该操作需要本地批准。请先在 CleanX 中批准 {} 操作，并提供 approval_token",
                operation.as_str()
            ),
            Some(json!({ "operation": operation.as_str(), "targets": targets })),
        ));
    };
    approval::consume_with_scope(home, token, operation, targets, scope)
        .map(|_| ())
        .map_err(|error| response_error(-32602, error.to_string(), None))
}

fn session_matches(session: &Option<ScanSession>, session_id: &str) -> bool {
    session
        .as_ref()
        .map(|session| session.session_id == session_id)
        .unwrap_or(false)
}

fn home() -> Result<std::path::PathBuf> {
    paths::home_dir()
}

fn internal(error: anyhow::Error) -> ErrorBody {
    response_error(-32603, error.to_string(), None)
}

fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "scan_dev_storage",
            "description": "只读扫描开发缓存、AI 模型残留与陈旧项目构建产物，返回可清理项及其 item_id、体积与风险等级。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["all", "global", "projects"], "default": "all" },
                    "roots": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
        json!({
            "name": "analyze_project_bloat",
            "description": "只读分析指定代码目录下的陈旧构建产物，返回占用的空间与闲置天数。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": { "type": "string", "description": "项目目录绝对路径或 ~/ 展开路径" }
                },
                "required": ["directory"]
            }
        }),
        json!({
            "name": "move_items_to_trash",
            "description": "将指定 item_id 移至 macOS 废纸篓。仅接受本次扫描返回的 item_id，且必须携带用户在本机批准的 approval_token（见 cleanx approve）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "scan_dev_storage 返回的会话 ID" },
                    "item_ids": { "type": "array", "items": { "type": "string" } },
                    "approval_token": { "type": "string", "description": "用户在本机生成的单次批准令牌" }
                },
                "required": ["session_id", "item_ids", "approval_token"]
            }
        }),
        json!({
            "name": "deduplicate_ai_models",
            "description": "通过 APFS clonefile 对重复的大模型权重做无损合并，默认仅预览；实际执行需 approval_token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dirs": { "type": "array", "items": { "type": "string" } },
                    "dry_run": { "type": "boolean", "default": true },
                    "min_mb": { "type": "integer", "default": 500 },
                    "approval_token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "analyze_storage",
            "description": "只读分析物理磁盘、分区、APFS 容器与各卷的占用情况。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "list_apps",
            "description": "只读列出已安装应用、残留文件、pkg 收据，以及启动项和后台服务。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "uninstall_apps",
            "description": "卸载应用并清理残留。默认只预览；dry_run=false 时必须提供 approval_token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "app_ids": { "type": "array", "items": { "type": "string" } },
                    "dry_run": { "type": "boolean", "default": true },
                    "approval_token": { "type": "string" }
                },
                "required": ["app_ids"]
            }
        }),
        json!({
            "name": "manage_startup_items",
            "description": "列出启动项与后台服务；启用或禁用需要 approval_token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "approval_token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_settings",
            "description": "读取自动清理策略：开发缓存 / AI 残留 / 陈旧项目各自的模式、阈值与最小体积。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "update_settings",
            "description": "更新自动清理策略（需要 approval_token）。mode 支持 off / notify / auto。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string", "enum": ["dev", "ai", "projects"] },
                    "mode": { "type": "string", "enum": ["off", "notify", "auto"] },
                    "threshold_value": { "type": "integer" },
                    "threshold_unit": { "type": "string", "enum": ["days", "months"] },
                    "min_size_mb": { "type": "integer" },
                    "scan_roots": { "type": "array", "items": { "type": "string" } },
                    "approval_token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "run_auto_clean",
            "description": "按当前自动清理策略扫描并清理。默认只预览；dry_run=false 时需要 approval_token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dry_run": { "type": "boolean", "default": true },
                    "approval_token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_audit_log",
            "description": "读取本地审计日志，查看历史清理操作。",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "default": 20 } }
            }
        }),
    ]
}

#[cfg(test)]
mod security {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    /// These tests mutate the process-wide HOME, so they must run one at a time.
    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    fn call(server: &mut Server, name: &str, arguments: Value) -> Result<Value, ErrorBody> {
        server.call_tool(&json!({ "name": name, "arguments": arguments }))
    }

    fn server() -> Server {
        Server {
            initialized: true,
            session: None,
        }
    }

    const SIDE_EFFECT_TOOLS: [&str; 4] = [
        "uninstall_apps",
        "deduplicate_ai_models",
        "manage_startup_items",
        "update_settings",
    ];

    #[test]
    fn side_effect_tools_require_approval() {
        let _guard = env_lock().lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("HOME", home.path());
        let mut server = server();

        for name in SIDE_EFFECT_TOOLS {
            let arguments = match name {
                "uninstall_apps" => json!({ "app_ids": ["a"], "dry_run": false }),
                "deduplicate_ai_models" => json!({ "dry_run": false }),
                "manage_startup_items" => json!({ "item_id": "x", "enabled": false }),
                _ => json!({ "category": "ai", "mode": "auto" }),
            };
            let error = call(&mut server, name, arguments).unwrap_err();
            assert!(
                error.message.contains("批准"),
                "{name} 必须要求本地批准，实际返回: {}",
                error.message
            );
        }
    }

    #[test]
    fn trash_requires_approval_or_valid_session_first() {
        let _guard = env_lock().lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("HOME", home.path());
        let mut server = server();
        let error = call(
            &mut server,
            "move_items_to_trash",
            json!({ "session_id": "x", "item_ids": ["a"] }),
        )
        .unwrap_err();
        // Either the session check or the approval check must reject the call.
        assert!(
            error.message.contains("批准") || error.message.contains("扫描会话"),
            "意外放行: {}",
            error.message
        );
    }

    #[test]
    fn read_only_tools_stay_open() {
        let _guard = env_lock().lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("HOME", home.path());
        let mut server = server();
        // get_settings is read-only and must not require a token.
        assert!(call(&mut server, "get_settings", json!({})).is_ok());
    }

    #[test]
    fn start_items_cannot_be_toggled_without_token() {
        let _guard = env_lock().lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("HOME", home.path());
        let mut server = server();
        let error = call(
            &mut server,
            "manage_startup_items",
            json!({ "item_id": "launch:test", "enabled": false }),
        )
        .unwrap_err();
        assert!(error.message.contains("批准"));
    }
}

#[cfg(test)]
mod approval_binding {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_scope_is_order_independent() {
        let a = json!({ "category": "ai", "mode": "auto", "threshold_value": 7 });
        let b = json!({ "threshold_value": 7, "mode": "auto", "category": "ai" });
        assert_eq!(settings_scope(&a), settings_scope(&b));
    }

    #[test]
    fn settings_scope_distinguishes_categories() {
        let ai = json!({ "category": "ai", "mode": "auto" });
        let dev = json!({ "category": "dev", "mode": "auto" });
        assert_ne!(settings_scope(&ai), settings_scope(&dev));
    }

    #[test]
    fn settings_scope_distinguishes_each_field() {
        let base = json!({ "mode": "auto" });
        for variant in [
            json!({ "mode": "off" }),
            json!({ "mode": "auto", "threshold_value": 3 }),
            json!({ "mode": "auto", "threshold_unit": "months" }),
            json!({ "mode": "auto", "min_size_mb": 10 }),
            json!({ "mode": "auto", "scan_roots": ["/tmp/a"] }),
        ] {
            assert_ne!(settings_scope(&base), settings_scope(&variant));
        }
    }

    #[test]
    fn settings_scope_is_stable_and_readable() {
        let one = json!({ "scan_roots": ["/a", "/b"], "mode": "notify" });
        assert_eq!(settings_scope(&one), "mode=notify;scan_roots=/a,/b");
        assert_eq!(settings_scope(&json!({})), "无变更");
    }
}
