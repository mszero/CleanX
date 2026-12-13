use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn cleanx(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cleanx"));
    command.env("HOME", home);
    command
}

fn call_mcp(home: &Path, mut arguments: Value, token: Option<&str>) -> Value {
    if let Some(token) = token {
        arguments["approval_token"] = json!(token);
    }
    let mut process = cleanx(home)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "update_settings", "arguments": arguments }
    });
    writeln!(process.stdin.take().unwrap(), "{request}").unwrap();
    let output = process.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn cli_and_mcp_share_the_approved_settings_scope() {
    let home = tempfile::tempdir().unwrap();
    let arguments = json!({"category": "ai", "mode": "notify"});
    let rejection = call_mcp(home.path(), arguments.clone(), None);
    let scope = rejection["error"]["data"]["scope_detail"].as_str().unwrap();

    let issued = cleanx(home.path())
        .args([
            "approve",
            "--operation",
            "settings",
            "--target",
            "settings",
            "--scope-detail",
            scope,
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        issued.status.success(),
        "{}",
        String::from_utf8_lossy(&issued.stderr)
    );
    let approval: Value = serde_json::from_slice(&issued.stdout).unwrap();
    let token = approval["token"].as_str().unwrap();
    let list = cleanx(home.path())
        .args(["approve", "--list", "--json"])
        .output()
        .unwrap();
    assert!(list.status.success());
    assert!(!String::from_utf8_lossy(&list.stdout).contains(token));

    let result = call_mcp(home.path(), arguments.clone(), Some(token));
    assert!(result["result"].is_object(), "{result}");
    assert!(call_mcp(home.path(), arguments, Some(token))["error"].is_object());
}
