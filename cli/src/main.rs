mod auth;
mod command;
mod output;

use std::{
    error::Error,
    io::{self, Write},
    process::ExitCode,
    time::Duration,
};

use clap::Parser;
use reqwest::{StatusCode, blocking::Client, header::ACCEPT, redirect::Policy};
use serde_json::{Value, json};

use auth::Credentials;
use command::{Cli, Command};

type CliResult<T> = Result<T, Box<dyn Error>>;

fn unpack(mut reply: Value, list_tools: bool) -> Result<Value, String> {
    if let Some(message) = reply["error"]["message"].as_str() {
        return Err(message.into());
    }
    let result = reply.get_mut("result").ok_or("Missing MCP result")?;
    if result["isError"] == true {
        return Err(result["content"][0]["text"]
            .as_str()
            .unwrap_or("MCP tool failed")
            .into());
    }
    if list_tools {
        if !result["tools"].is_array() {
            return Err("Missing MCP tool list".into());
        }
        return Ok(result.take());
    }
    result
        .get_mut("structuredContent")
        .map(Value::take)
        .ok_or_else(|| "Missing MCP tool output".into())
}

fn request(credentials: &Credentials, method: &str, params: Value) -> CliResult<Value> {
    // YANRR serves stateless MCP. Each request carries the token and needs no session.
    let response = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30))
        .build()?
        .post(credentials.endpoint.clone())
        .bearer_auth(&credentials.token)
        .header(ACCEPT, "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25")
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .send()?;
    match response.status() {
        StatusCode::UNAUTHORIZED => {
            return Err("HTTP 401. Check YANRR_MCP_TOKEN or run 'yanrr auth login' again.".into());
        }
        status if !status.is_success() => {
            return Err(
                format!("HTTP {status}. Check YANRR_MCP_URL and whether MCP is enabled.").into(),
            );
        }
        _ => {}
    }
    Ok(unpack(response.json()?, method == "tools/list")?)
}

fn run() -> CliResult<()> {
    let Cli { json, mut command } = Cli::parse();
    let result = match &mut command {
        Command::Auth(auth) => auth.run()?,
        command => {
            let (credentials, _) = Credentials::load()?.ok_or("Run 'yanrr auth login' first.")?;
            command.read_content()?;
            request(&credentials, "tools/call", json!(command))?
        }
    };
    let mut stdout = io::stdout().lock();
    if json {
        serde_json::to_writer_pretty(&mut stdout, &result)?;
        writeln!(stdout)?;
    } else {
        writeln!(stdout, "{}", output::render(&command, &result)?)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yanrr: {}", output::line(&error.to_string()));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_typed_but_ids_and_cursors_remain_strings() {
        let cli = Cli::parse_from([
            "yanrr",
            "list-entries",
            "--feed-id",
            "1234567890123456789",
            "--unread-only",
            "--starred-only",
            "--cursor",
            "123_7",
            "--limit",
            "3",
        ]);
        assert_eq!(
            json!(cli.command),
            json!({
                "name": "list_entries", "arguments": {
                    "feedId": "1234567890123456789", "unreadOnly": true, "starredOnly": true,
                    "cursor": "123_7", "limit": 3
                }
            })
        );
    }

    #[test]
    fn edits_distinguish_a_cleared_field_from_an_omitted_one() {
        let cli = Cli::parse_from([
            "yanrr",
            "update-inbox-entry",
            "42",
            "--revision",
            "2",
            "--url=",
        ]);
        assert_eq!(
            json!(cli.command),
            json!({
                "name":"update_inbox_entry", "arguments": {"entryId":"42","revision":2,"url":""}
            })
        );
    }

    #[test]
    fn rpc_denials_and_tool_failures_report_the_server_message() {
        let denied = json!({"error":{"code":-32600,"message":"Missing inbox permission"}});
        let conflict = json!({"result":{"isError":true,"content":[{"type":"text","text":"Revision conflict"}]}});
        assert_eq!(
            unpack(denied, false).unwrap_err(),
            "Missing inbox permission"
        );
        assert_eq!(unpack(conflict, false).unwrap_err(), "Revision conflict");
    }
}
