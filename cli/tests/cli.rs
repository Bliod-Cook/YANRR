use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_yanrr"));
    command
        .env_remove("YANRR_MCP_URL")
        .env_remove("YANRR_MCP_TOKEN");
    command
}

#[test]
fn help_is_available_offline() {
    let output = cli().arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for name in [
        "list-feeds",
        "list-entries",
        "search-entries",
        "get-entry",
        "list-recent-reads",
        "list-inboxes",
        "add-to-inbox",
        "update-inbox-entry",
        "YANRR_MCP_URL",
        "YANRR_MCP_TOKEN",
    ] {
        assert!(help.contains(name), "{name} missing from {help}");
    }
}

#[test]
fn an_edit_requires_the_current_revision() {
    let output = cli()
        .args(["update-inbox-entry", "42", "--url="])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--revision")
    );
}

#[test]
fn a_missing_token_fails_before_connecting() {
    let output = cli()
        .env("YANRR_MCP_URL", "http://127.0.0.1:1/api/mcp")
        .arg("list-feeds")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("YANRR_MCP_TOKEN")
    );
}

fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("yanrr_test"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("yanrr_test"));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_validates_before_saving_and_logout_only_removes_local_access() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = format!("http://{}/reader", listener.local_addr().unwrap());
    let endpoint = format!("{site}/api/mcp");
    let app = Router::new().route(
        "/reader/api/mcp",
        post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            let result = match headers["authorization"].to_str().unwrap() {
                "Bearer yanrr_test" if body["method"] == "tools/list" => json!({"tools":[]}),
                "Bearer yanrr_test" if body["params"]["name"] == "list_feeds" => {
                    json!({"structuredContent":{"feeds":[]}})
                }
                "Bearer malformed" => json!({}),
                _ => return Err(StatusCode::UNAUTHORIZED),
            };
            Ok(Json(json!({"jsonrpc":"2.0","id":1,"result":result})))
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("yanrr-cli").join(".env");
    let local = || {
        let mut cmd = cli();
        cmd.env("APPDATA", dir.path())
            .env("XDG_CONFIG_HOME", dir.path());
        cmd
    };
    let login = |url: &str, token: &str| {
        let mut child = local()
            .args(["auth", "login"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{url}\n{token}").unwrap();
        child.wait_with_output().unwrap()
    };
    success(login(&format!("{site}/"), "yanrr_test"));
    let status = || success(local().args(["auth", "status"]).output().unwrap());
    assert_eq!(status()["endpoint"], endpoint);
    assert_eq!(status()["source"], json!(file));
    let contents = fs::read(&file).unwrap();
    for (token, message) in [
        ("rejected", "HTTP 401"),
        ("malformed", "Missing MCP tool list"),
    ] {
        let failed = login(&endpoint, token);
        assert!(!failed.status.success());
        assert!(failed.stdout.is_empty());
        assert!(String::from_utf8_lossy(&failed.stderr).contains(message));
        assert_eq!(fs::read(&file).unwrap(), contents);
    }
    assert_eq!(
        success(local().arg("list-feeds").output().unwrap()),
        json!({"feeds":[]})
    );

    let override_url = "https://other.example/proxy/custom-mcp";
    let mut env = local();
    env.args(["auth", "status"])
        .env("YANRR_MCP_URL", override_url);
    assert!(!env.output().unwrap().status.success());
    let overridden = success(
        env.env("YANRR_MCP_TOKEN", "yanrr_test_env")
            .output()
            .unwrap(),
    );
    assert_eq!(overridden["endpoint"], override_url);
    assert_eq!(overridden["source"], "environment");
    success(local().args(["auth", "logout"]).output().unwrap());
    assert!(!file.exists());
    assert_eq!(status()["configured"], false);
    assert!(env.output().unwrap().status.success());
}
