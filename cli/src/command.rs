use std::io;

use clap::{Args, Parser, Subcommand};
use serde::Serialize;

use crate::auth::Auth;

#[derive(Args, Serialize)]
pub struct Page {
    /// Entries per page (default 20, maximum 50).
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u64>,
    /// Continue from the previous page's nextCursor.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<String>,
}

/// Read YANRR feeds and manage inbox entries.
#[derive(Parser)]
#[command(
    name = "yanrr",
    version,
    after_help = "Run 'yanrr auth login' or set both YANRR_MCP_URL and YANRR_MCP_TOKEN."
)]
pub struct Cli {
    /// Print the full result as JSON.
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Serialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    /// Manage the local server URL and MCP token.
    #[command(subcommand)]
    #[serde(skip)]
    Auth(Auth),
    /// List subscriptions and unread counts.
    #[command(alias = "list_feeds")]
    ListFeeds {},
    /// List entries, newest first.
    #[command(alias = "list_entries")]
    ListEntries {
        #[arg(long, conflicts_with = "inbox")]
        #[serde(skip_serializing_if = "Option::is_none")]
        feed_id: Option<String>,
        #[arg(long, value_name = "HANDLE")]
        #[serde(skip_serializing_if = "Option::is_none")]
        inbox: Option<String>,
        #[arg(long)]
        unread_only: bool,
        /// Show only starred entries, most recently starred first.
        #[arg(long)]
        starred_only: bool,
        #[command(flatten)]
        #[serde(flatten)]
        page: Page,
    },
    /// Search entry titles and text.
    #[command(alias = "search_entries")]
    SearchEntries {
        query: String,
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        feed_id: Option<String>,
        #[command(flatten)]
        #[serde(flatten)]
        page: Page,
    },
    /// Read an entry without marking it read.
    #[command(alias = "get_entry")]
    GetEntry {
        id: String,
        /// Continue from the previous piece's nextOffset.
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
    },
    /// List recently opened entries.
    #[command(alias = "list_recent_reads")]
    ListRecentReads(Page),
    /// List inboxes and the token's permissions in each.
    #[command(alias = "list_inboxes")]
    ListInboxes {},
    /// Add an unread entry.
    #[command(alias = "add_to_inbox")]
    AddToInbox {
        #[arg(long)]
        title: String,
        /// Required if multiple inboxes allow adding entries.
        #[arg(long, value_name = "HANDLE")]
        #[serde(skip_serializing_if = "Option::is_none")]
        inbox: Option<String>,
        /// Markdown body, or - for stdin.
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// Edit an inbox entry, leaving unspecified fields unchanged.
    #[command(alias = "update_inbox_entry")]
    UpdateInboxEntry {
        entry_id: String,
        /// Current revision from get-entry or the last successful write.
        #[arg(long)]
        revision: i32,
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Replace the Markdown body. Use - for stdin or --content= to clear.
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        /// Replace the link. Use --url= to clear.
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
}

impl Command {
    pub fn read_content(&mut self) -> io::Result<()> {
        match self {
            Self::AddToInbox {
                content: Some(body),
                ..
            }
            | Self::UpdateInboxEntry {
                content: Some(body),
                ..
            } if body == "-" => {
                *body = io::read_to_string(io::stdin().lock())?;
            }
            _ => {}
        }
        Ok(())
    }
}
