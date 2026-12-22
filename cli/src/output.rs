use serde_json::Value;

use crate::{CliResult, Command, auth::Auth};

/// Keep server-supplied metadata on one line and out of terminal control sequences.
pub fn line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(char::is_control, "")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(line).filter(|s| !s.is_empty())
}

fn field(value: &Value) -> String {
    match value {
        Value::Number(n) => n.to_string(),
        _ => text(value).unwrap_or_else(|| "—".into()),
    }
}

fn time(value: &Value) -> Option<String> {
    let stamp = text(value)?;
    // The server emits RFC 3339 timestamps in UTC.
    if let Some(utc) = stamp.strip_suffix('Z').and_then(|s| s.get(..16)) {
        return Some(format!("{} UTC", utc.replace('T', " ")));
    }
    Some(stamp)
}

fn source(item: &Value) -> Option<String> {
    text(&item["feedTitle"]).or_else(|| text(&item["inbox"]))
}

fn entry(item: &Value) -> String {
    let read = if item["read"] == false { "●" } else { "○" };
    let star = if item["starred"] == true { "★" } else { " " };
    let title = text(&item["title"])
        .or_else(|| text(&item["excerpt"]))
        .or_else(|| text(&item["url"]))
        .unwrap_or_else(|| "无标题".into());
    let mut row = format!(
        "{read}{star}  {}  {}  {title}",
        field(&item["id"]),
        source(item).unwrap_or_else(|| "—".into())
    );
    if let Some(opened) = time(&item["openedAt"]) {
        row.push_str(&format!("  {opened}"));
    }
    if let Some(snippet) = text(&item["snippet"]) {
        row.push_str(&format!("\n    {snippet}"));
    }
    row
}

fn entry_text(item: &Value) -> String {
    let mut lines = vec![text(&item["title"]).unwrap_or_else(|| "无标题".into())];
    let metadata = [
        source(item),
        text(&item["author"]),
        time(&item["publishedAt"]),
        item["revision"].as_i64().map(|v| format!("revision {v}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if !metadata.is_empty() {
        lines.push(metadata.join(" · "));
    }
    lines.extend(text(&item["url"]));
    if let Some(body) = item["content"].as_str().filter(|s| !s.is_empty()) {
        lines.push(String::new());
        lines.push(body.replace(|c: char| c.is_control() && c != '\n' && c != '\t', ""));
    }
    if let Some(offset) = item["nextOffset"].as_u64() {
        lines.push(format!("\n继续阅读  --offset {offset}"));
    }
    lines.join("\n")
}

fn list(value: &Value, empty: &str, row: fn(&Value) -> String) -> CliResult<String> {
    let items = value
        .as_array()
        .ok_or("未识别的列表格式，可加 --json 查看原始数据")?;
    if items.is_empty() {
        return Ok(empty.into());
    }
    Ok(items.iter().map(row).collect::<Vec<_>>().join("\n"))
}

pub fn render(command: &Command, data: &Value) -> CliResult<String> {
    let output = match command {
        Command::Auth(Auth::Login) => format!("登录成功，凭据已保存到 {}", field(&data["saved"])),
        Command::Auth(Auth::Logout) => "已清除本地凭据。".into(),
        Command::Auth(Auth::Status) if data["configured"] == false => {
            "未登录。请运行 yanrr auth login".into()
        }
        Command::Auth(Auth::Status) => {
            let source = match data["source"].as_str() {
                Some("environment") => "环境变量".into(),
                _ => field(&data["source"]),
            };
            format!(
                "服务器  {}\n凭据来源  {source}（未联网验证）",
                field(&data["endpoint"])
            )
        }
        Command::ListFeeds {} => list(&data["feeds"], "暂无订阅源", |feed| {
            let mut row = format!(
                "{}  {}  {} 条未读",
                field(&feed["id"]),
                field(&feed["title"]),
                field(&feed["unread"])
            );
            if let Some(error) = text(&feed["error"]) {
                row.push_str(&format!("  刷新失败  {error}"));
            }
            row
        })?,
        Command::ListEntries { .. }
        | Command::SearchEntries { .. }
        | Command::ListRecentReads(_) => {
            let mut rows = list(&data["entries"], "暂无文章", entry)?;
            if let Some(cursor) = text(&data["nextCursor"]) {
                rows.push_str(&format!("\n\n下一页参数  --cursor {cursor}"));
            }
            rows
        }
        Command::GetEntry { .. } => entry_text(data),
        Command::ListInboxes {} => list(&data["inboxes"], "暂无收件箱", |inbox| {
            let permissions = inbox["permissions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(text)
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}  {}  {permissions}",
                field(&inbox["handle"]),
                field(&inbox["title"])
            )
        })?,
        Command::AddToInbox { .. } | Command::UpdateInboxEntry { .. } => {
            let action = if matches!(command, Command::AddToInbox { .. }) {
                "已添加"
            } else {
                "已更新"
            };
            format!(
                "{action}  {}  文章 {}  revision {}",
                field(&data["inbox"]),
                field(&data["entryId"]),
                field(&data["revision"])
            )
        }
    };
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn entry_text_preserves_paragraphs_and_exposes_edit_and_continuation_values() {
        let data = json!({
            "title": "日报", "inbox": "digest", "revision": 3, "url": "https://example.org",
            "content": "第一段\n\n第二段\u{1b}[0m", "nextOffset": 10000
        });
        let text = entry_text(&data);
        assert!(text.contains("digest"));
        assert!(text.contains("revision 3"));
        assert!(text.contains("https://example.org\n\n第一段\n\n第二段"));
        assert!(!text.contains('\u{1b}'));
        assert!(text.ends_with("--offset 10000"));
    }

    #[test]
    fn search_and_history_keep_the_information_specific_to_each_result() {
        let mut data = json!({"id":"81", "read":true, "title":null, "excerpt":"无标题正文"});
        data["snippet"] = json!("匹配\n片段");
        assert!(entry(&data).contains("无标题正文\n    匹配 片段"));
        data["snippet"] = Value::Null;
        data["openedAt"] = json!("2026-12-22T01:23:45.000Z");
        assert!(entry(&data).contains("2026-12-22 01:23 UTC"));
    }
}
