//! The tools. They show entries as the user's timeline does: those of feeds rewritten by the user's rules and without
//! blocked ones, and those of inboxes as they arrived.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fmt::Display,
};

use axum::http::request::Parts;
use chrono::{DateTime, Utc};
use rmcp::{
    Json,
    handler::server::{tool::Extension, wrapper::Parameters},
    tool, tool_router,
};
use schemars::JsonSchema;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, DbBackend, DbErr, EntityTrait,
    FromQueryResult, QueryFilter, Statement,
};
use serde::{Deserialize, Serialize};

use super::{
    super::{
        entries::{self, INBOX_TIMELINE, Params, SEARCH_TIME, TIMELINE},
        inboxes::{NewEntry, deliver},
    },
    Server, VISIBLE, lacks, principal,
    tokens::{Principal, Scope},
};
use crate::{
    entity::{inbox, subscription},
    fetch::{language, parse},
    html, id,
    rules::Rules,
    search::{self, Within},
    time::iso,
};

const PAGE_SIZE: u64 = 20;
const MAX_PAGE_SIZE: u64 = 50;
/// Characters of an entry's text answered at a time.
const TEXT_PAGE: usize = 10_000;
const ENTRY_NOT_FOUND: &str = "No such entry among those the token may read";

/// A tool's answer, or what went wrong for the agent to read.
type ToolResult<T> = Result<Json<T>, String>;

/// A failure of the server, which is logged and not described to the agent.
fn internal(err: impl Display) -> String {
    tracing::error!("an MCP tool failed: {err}");
    "Internal error".into()
}

fn page_size(limit: Option<u64>) -> u64 {
    limit.unwrap_or(PAGE_SIZE).clamp(1, MAX_PAGE_SIZE)
}

fn parse_id(id: &str, what: &str) -> Result<i64, String> {
    id::parse(id).ok_or_else(|| format!("Invalid {what}"))
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum View {
    Articles,
    Social,
    Pictures,
    Videos,
    Audio,
    Notifications,
}

impl From<i16> for View {
    fn from(view: i16) -> Self {
        match view {
            1 => Self::Social,
            2 => Self::Pictures,
            3 => Self::Videos,
            4 => Self::Audio,
            5 => Self::Notifications,
            _ => Self::Articles,
        }
    }
}

#[derive(FromQueryResult)]
struct FollowedFeed {
    feed_id: i64,
    title: Option<String>,
    category: Option<String>,
    view: i16,
    site_url: Option<String>,
    unread: i64,
    hidden: bool,
    error_message: Option<String>,
}

/// A feed the user follows. Its URL is left out: it may hold a key.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Feed {
    id: String,
    title: Option<String>,
    category: Option<String>,
    view: View,
    site_url: Option<String>,
    /// Unread entries.
    unread: i64,
    /// Left out of `list_entries` unless asked for by id.
    hidden_from_timeline: bool,
    /// Why the feed last failed to refresh.
    error: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Feeds {
    feeds: Vec<Feed>,
}

/// An entry in short, of a feed or an inbox.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Summary {
    id: String,
    /// None for an inbox entry.
    feed_id: Option<String>,
    /// The handle of its inbox; none for a feed entry.
    inbox: Option<String>,
    /// The title of its feed or inbox.
    feed_title: Option<String>,
    title: Option<String>,
    url: Option<String>,
    author: Option<String>,
    published_at: String,
    read: bool,
    /// Inbox entries never are.
    starred: bool,
    /// The start of its text.
    excerpt: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Entries {
    entries: Vec<Summary>,
    /// Passed back for the next page; none after the last.
    next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Found {
    #[serde(flatten)]
    summary: Summary,
    /// Where its text has the words its title lacks.
    snippet: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct FoundEntries {
    entries: Vec<Found>,
    /// Passed back for the next page; none after the last.
    next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Opened {
    #[serde(flatten)]
    summary: Summary,
    opened_at: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct OpenedEntries {
    entries: Vec<Opened>,
    /// Passed back for the next page; none after the last.
    next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct EntryText {
    #[serde(flatten)]
    summary: Summary,
    /// Its text, a line per paragraph, a piece at a time.
    content: String,
    /// Passed back as `offset` for the next piece; none after the last.
    next_offset: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ListEntries {
    /// A feed of `list_feeds` to list only.
    feed_id: Option<String>,
    /// An inbox to list only, by the handle its entries give.
    inbox: Option<String>,
    /// Only unread entries.
    #[serde(default)]
    unread_only: bool,
    /// Only starred entries, latest starred first, also of feeds no longer followed.
    #[serde(default)]
    starred_only: bool,
    /// Entries per page: 20 unless given, 50 at most.
    limit: Option<u64>,
    /// The `nextCursor` of the previous page.
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SearchEntries {
    /// Words the entries have, in their title or text.
    query: String,
    /// A feed of `list_feeds` to search only.
    feed_id: Option<String>,
    /// Entries per page: 20 unless given, 50 at most.
    limit: Option<u64>,
    /// The `nextCursor` of the previous page.
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct GetEntry {
    /// The entry's id.
    id: String,
    /// The `nextOffset` of the previous piece.
    offset: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct ListRecentReads {
    /// Entries per page: 20 unless given, 50 at most.
    limit: Option<u64>,
    /// The `nextCursor` of the previous page.
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct AddToInbox {
    /// The entry's title.
    title: String,
    /// The entry's text, in Markdown.
    content: Option<String>,
    /// The web page it is about.
    url: Option<String>,
    /// The handle of the inbox to add it to; needed when the token may add to more than one.
    inbox: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Added {
    /// The handle of the inbox it was added to.
    inbox: String,
}

/// `markdown` as HTML, with GitHub's tables and strikethrough.
fn markdown_to_html(markdown: &str) -> String {
    use pulldown_cmark::{Options, Parser, html::push_html};
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut html = String::new();
    push_html(&mut html, Parser::new_ext(markdown, options));
    html
}

/// Where a listing newest first goes on: after the entry `id` at `time`. Microseconds, as the database keeps them,
/// so that entries of one millisecond are neither skipped nor repeated.
struct Cursor {
    time: DateTime<Utc>,
    id: i64,
}

impl Cursor {
    fn parse(text: &str) -> Result<Self, String> {
        let invalid = || "Invalid cursor".to_string();
        let (micros, id) = text.split_once('_').ok_or_else(invalid)?;
        let micros = micros.parse().map_err(|_| invalid())?;
        Ok(Self {
            time: DateTime::from_timestamp_micros(micros).ok_or_else(invalid)?,
            id: id.parse().map_err(|_| invalid())?,
        })
    }

    fn of(shown: &Shown) -> String {
        format!("{}_{}", shown.time.timestamp_micros(), shown.id)
    }
}

/// Clauses after [`TIMELINE`] or [`INBOX_TIMELINE`] for a page of `limit` of what `conditions` select, ordered by
/// `time` newest first, with one more entry when there are more.
fn paginated(
    conditions: &str,
    time: &str,
    cursor: Option<&Cursor>,
    params: &mut Params,
    limit: u64,
) -> String {
    let mut sql = format!("WHERE {conditions}");
    if let Some(cursor) = cursor {
        let (at, id) = (params.bind(cursor.time), params.bind(cursor.id));
        sql += &format!(" AND ({time}, e.id) < ({at}, {id})");
    }
    sql + &format!(" ORDER BY {time} DESC, e.id DESC LIMIT {}", limit + 1)
}

/// The page of `limit` from what [`paginated`] selected, and the cursor to the rest.
fn page(mut shown: Vec<Shown>, limit: u64) -> (Vec<Shown>, Option<String>) {
    let more = shown.len() as u64 > limit;
    shown.truncate(limit as usize);
    let next = more.then(|| shown.last().map(Cursor::of)).flatten();
    (shown, next)
}

/// An entry as the tools show it, and the time its listing orders it by.
struct Shown {
    id: i64,
    rewritten: bool,
    summary: Summary,
    /// What a reader shows of it, when asked for: its content, or its description without one.
    html: Option<String>,
    time: DateTime<Utc>,
}

impl Shown {
    /// The entry's text as a reader sees it, a line per paragraph.
    fn text(&self) -> String {
        let lines: Vec<String> = html::visible(self.html.as_deref().unwrap_or_default())
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect();
        lines.join("\n")
    }
}

/// What a reader shows of an entry: its content, or its description without one.
fn body(content: Option<&str>, description: Option<&str>) -> String {
    let content = content.filter(|content| !content.trim().is_empty());
    content.or(description).unwrap_or_default().into()
}

/// The feed entries `clauses` select on [`TIMELINE`] with the `time` they are ordered by, in order, as the user's
/// rules show them; with their content only if `content`.
async fn shown(
    db: &DatabaseConnection,
    user_id: &str,
    clauses: &str,
    time: &str,
    params: Params,
    content: bool,
) -> Result<Vec<Shown>, DbErr> {
    let rules = Rules::load(db, user_id).await?;
    let columns = entries::marked_columns(content || rules.reads_content());
    let sql = format!("SELECT {columns}, {time} AS time {TIMELINE} {clauses}");
    let statement = Statement::from_sql_and_values(DbBackend::Postgres, sql, params.0);
    let rows = db.query_all_raw(statement).await?;
    let mut marked = Vec::new();
    for row in &rows {
        let time: DateTime<Utc> = row.try_get("", "time")?;
        marked.push((entries::marked(row)?, time));
    }
    let feeds = entries::feeds(db, marked.iter().map(|((entry, _), _)| entry.feed_id)).await?;
    let shown = marked
        .into_iter()
        .map(|((entry, marks), time)| {
            let feed = &feeds[&entry.feed_id];
            let (entry, settings) = entries::personalize(&rules, feed, entry, &marks);
            let html =
                content.then(|| body(entry.content.as_deref(), entry.description.as_deref()));
            let feed_title = marks.subscription_title.or_else(|| feed.title.clone());
            Shown {
                id: entry.id,
                rewritten: settings.is_some_and(|s| s.rewrite_rules.is_some()),
                summary: Summary {
                    id: entry.id.to_string(),
                    feed_id: Some(entry.feed_id.to_string()),
                    inbox: None,
                    feed_title,
                    title: entry.title,
                    url: entry.url,
                    author: entry.author,
                    published_at: iso(entry.published_at),
                    read: marks.read,
                    starred: marks.collected_at.is_some(),
                    excerpt: entry.description,
                },
                html,
                time,
            }
        })
        .collect();
    Ok(shown)
}

/// The user's inbox entries `clauses` select on [`INBOX_TIMELINE`], in order, each listed by when it was published;
/// with their content only if `content`.
async fn inboxed(
    db: &DatabaseConnection,
    clauses: &str,
    params: Params,
    content: bool,
) -> Result<Vec<Shown>, DbErr> {
    let columns = entries::inboxed_columns(content);
    let sql = format!("SELECT {columns} {INBOX_TIMELINE} {clauses}");
    let statement = Statement::from_sql_and_values(DbBackend::Postgres, sql, params.0);
    let rows = db.query_all_raw(statement).await?;
    rows.iter()
        .map(|row| {
            let (entry, inbox) = entries::inboxed(row)?;
            let html =
                content.then(|| body(entry.content.as_deref(), entry.description.as_deref()));
            Ok(Shown {
                id: entry.id,
                rewritten: false,
                summary: Summary {
                    id: entry.id.to_string(),
                    feed_id: None,
                    inbox: Some(inbox.handle),
                    feed_title: inbox.title,
                    title: entry.title,
                    url: entry.url,
                    author: entry.author,
                    published_at: iso(entry.published_at),
                    read: entry.read,
                    starred: false,
                    excerpt: entry.description,
                },
                html,
                time: entry.published_at,
            })
        })
        .collect()
}

/// Whose entries a token may read: those of feeds with `entries:read`, those of inboxes with `inboxes:read`.
#[derive(Clone, Copy)]
struct Reads {
    feeds: bool,
    inboxes: bool,
}

impl Reads {
    fn of(principal: &Principal) -> Self {
        Self {
            feeds: principal.scopes.contains(&Scope::Entries),
            inboxes: principal.scopes.contains(&Scope::Inboxes),
        }
    }
}

/// The entries among `ids` that `reads` covers, as the tools show them; with their content only if `content`.
async fn readable_among(
    db: &DatabaseConnection,
    user_id: &str,
    reads: Reads,
    ids: Vec<i64>,
    content: bool,
) -> Result<Vec<Shown>, DbErr> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    if reads.feeds {
        let mut params = Params(vec![user_id.into()]);
        let clauses = format!(
            "WHERE e.id = ANY({}) AND {VISIBLE}",
            params.bind(ids.clone())
        );
        found = shown(db, user_id, &clauses, "e.published_at", params, content).await?;
    }
    if reads.inboxes {
        let mut params = Params(vec![user_id.into()]);
        let clauses = format!("WHERE e.id = ANY({})", params.bind(ids));
        found.extend(inboxed(db, &clauses, params, content).await?);
    }
    Ok(found)
}

/// A page of the feed entries `args` asks for, as [`paginated`] selects it.
async fn feed_page(
    db: &DatabaseConnection,
    user_id: &str,
    args: &ListEntries,
    feed_id: Option<i64>,
    cursor: Option<&Cursor>,
    limit: u64,
) -> Result<Vec<Shown>, String> {
    let mut params = Params(vec![user_id.into()]);
    let mut conditions = vec!["b.entry_id IS NULL".to_string()];
    let time = if args.starred_only {
        conditions.push("c.entry_id IS NOT NULL".into());
        "c.created_at"
    } else {
        conditions.push("s.feed_id IS NOT NULL".into());
        "e.published_at"
    };
    match feed_id {
        Some(feed_id) => {
            if !args.starred_only {
                let followed = subscription::Entity::find_by_id((user_id.to_string(), feed_id))
                    .one(db)
                    .await
                    .map_err(internal)?;
                followed.ok_or("The user does not follow this feed")?;
            }
            conditions.push(format!("e.feed_id = {}", params.bind(feed_id)));
        }
        None if !args.starred_only => {
            conditions.push("s.hide_from_timeline IS NOT TRUE".into());
        }
        None => {}
    }
    if args.unread_only {
        conditions.push("u.entry_id IS NOT NULL".into());
    }
    let clauses = paginated(&conditions.join(" AND "), time, cursor, &mut params, limit);
    shown(db, user_id, &clauses, time, params, false)
        .await
        .map_err(internal)
}

/// A page of the inbox entries `args` asks for, as [`paginated`] selects it.
async fn inbox_page(
    db: &DatabaseConnection,
    user_id: &str,
    args: &ListEntries,
    cursor: Option<&Cursor>,
    limit: u64,
) -> Result<Vec<Shown>, String> {
    let mut params = Params(vec![user_id.into()]);
    let mut conditions = vec!["TRUE".to_string()];
    if let Some(handle) = &args.inbox {
        let owned = inbox::Entity::find_by_id(handle.as_str())
            .filter(inbox::Column::UserId.eq(user_id))
            .one(db)
            .await
            .map_err(internal)?;
        owned.ok_or("The user has no such inbox")?;
        conditions.push(format!("e.inbox_handle = {}", params.bind(handle.clone())));
    }
    if args.unread_only {
        conditions.push("NOT e.read".into());
    }
    let time = "e.published_at";
    let clauses = paginated(&conditions.join(" AND "), time, cursor, &mut params, limit);
    inboxed(db, &clauses, params, false).await.map_err(internal)
}

/// A search of what a token may read: the feeds the user follows, or one of them, and their inboxes.
struct Searched {
    reads: Reads,
    feed_id: Option<i64>,
}

impl search::Scope for Searched {
    async fn within(
        &self,
        db: &DatabaseConnection,
        user_id: &str,
    ) -> Result<Option<Within>, DbErr> {
        let mut params = Params(vec![user_id.into()]);
        let mut selects = Vec::new();
        if self.reads.feeds {
            let mut sql =
                "SELECT 'f' || feed_id AS source FROM subscriptions WHERE user_id = $1".to_string();
            if let Some(feed_id) = self.feed_id {
                sql += &format!(" AND feed_id = {}", params.bind(feed_id));
            }
            selects.push(sql);
        }
        if self.reads.inboxes && self.feed_id.is_none() {
            selects.push("SELECT 'i' || handle AS source FROM inboxes WHERE user_id = $1".into());
        }
        let sources = entries::column(db, selects.join(" UNION ALL "), params, "source").await?;
        Ok(Some(Within::Sources(sources)))
    }

    async fn readable(
        &self,
        db: &DatabaseConnection,
        user_id: &str,
        ids: &[i64],
    ) -> Result<HashSet<i64>, DbErr> {
        let mut selects = Vec::new();
        if self.reads.feeds {
            selects.push(format!(
                "SELECT e.id {TIMELINE} WHERE e.id = ANY($2) AND s.feed_id IS NOT NULL AND b.entry_id IS NULL"
            ));
        }
        if self.reads.inboxes {
            selects.push(format!("SELECT e.id {INBOX_TIMELINE} WHERE e.id = ANY($2)"));
        }
        let params = Params(vec![user_id.into(), ids.to_vec().into()]);
        let ids: Vec<i64> = entries::column(db, selects.join(" UNION ALL "), params, "id").await?;
        Ok(ids.into_iter().collect())
    }
}

#[tool_router(router = tool_router, vis = "pub(super)")]
impl Server {
    /// The feeds the user follows, with how many of their entries are unread.
    #[tool(annotations(read_only_hint = true))]
    async fn list_feeds(&self, Extension(parts): Extension<Parts>) -> ToolResult<Feeds> {
        let sql = "SELECT s.feed_id, COALESCE(NULLIF(s.title, ''), f.title) AS title, s.category, s.view,
                f.site_url, s.hide_from_timeline IS TRUE AS hidden, f.error_message,
                (SELECT count(*) FROM unreads u WHERE u.user_id = s.user_id AND u.feed_id = s.feed_id) AS unread
            FROM subscriptions s JOIN feeds f ON f.id = s.feed_id
            WHERE s.user_id = $1 ORDER BY s.created_at, s.feed_id";
        let values = [principal(&parts).user_id.clone().into()];
        let statement = Statement::from_sql_and_values(DbBackend::Postgres, sql, values);
        let rows = FollowedFeed::find_by_statement(statement)
            .all(&self.state.db)
            .await
            .map_err(internal)?;
        let feeds = rows
            .into_iter()
            .map(|row| Feed {
                id: row.feed_id.to_string(),
                title: row.title,
                category: row.category,
                view: row.view.into(),
                site_url: row.site_url,
                unread: row.unread,
                hidden_from_timeline: row.hidden,
                error: row.error_message,
            })
            .collect();
        Ok(Json(Feeds { feeds }))
    }

    /// A page of entries in short, newest first: of one feed or inbox, or of every followed feed not hidden from the
    /// timeline and every inbox. Feed entries need the entries:read scope, inbox entries inboxes:read.
    #[tool(annotations(read_only_hint = true))]
    async fn list_entries(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<ListEntries>,
    ) -> ToolResult<Entries> {
        let (db, principal) = (&self.state.db, principal(&parts));
        let (user_id, reads) = (&principal.user_id, Reads::of(principal));
        let limit = page_size(args.limit);
        let cursor = args.cursor.as_deref().map(Cursor::parse).transpose()?;
        let feed_id = args
            .feed_id
            .as_deref()
            .map(|id| parse_id(id, "feed id"))
            .transpose()?;
        if feed_id.is_some() && args.inbox.is_some() {
            return Err("Pass a feedId or an inbox, not both".into());
        }
        if (feed_id.is_some() || args.starred_only) && !reads.feeds {
            return Err(lacks(&[Scope::Entries]));
        }
        if args.inbox.is_some() && !reads.inboxes {
            return Err(lacks(&[Scope::Inboxes]));
        }
        let mut shown = Vec::new();
        if reads.feeds && args.inbox.is_none() {
            shown = feed_page(db, user_id, &args, feed_id, cursor.as_ref(), limit).await?;
        }
        // Inbox entries are never starred.
        if reads.inboxes && feed_id.is_none() && !args.starred_only {
            shown.extend(inbox_page(db, user_id, &args, cursor.as_ref(), limit).await?);
        }
        shown.sort_by_key(|shown| Reverse((shown.time, shown.id)));
        let (shown, next_cursor) = page(shown, limit);
        Ok(Json(Entries {
            entries: shown.into_iter().map(|shown| shown.summary).collect(),
            next_cursor,
        }))
    }

    /// A page of the entries of followed feeds and of inboxes that have all the words of the query, those with the
    /// most of them in their title first, then newest. New entries take a moment to become searchable.
    #[tool(annotations(read_only_hint = true))]
    async fn search_entries(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<SearchEntries>,
    ) -> ToolResult<FoundEntries> {
        let (db, principal) = (&self.state.db, principal(&parts));
        let (user_id, reads) = (&principal.user_id, Reads::of(principal));
        let query = args.query.trim();
        if query.is_empty() {
            return Err("The query is empty".into());
        }
        let limit = page_size(args.limit) as usize;
        let after = args
            .cursor
            .as_deref()
            .map(|id| parse_id(id, "cursor"))
            .transpose()?;
        let feed_id = args
            .feed_id
            .as_deref()
            .map(|id| parse_id(id, "feed id"))
            .transpose()?;
        if feed_id.is_some() && !reads.feeds {
            return Err(lacks(&[Scope::Entries]));
        }
        let scope = Searched { reads, feed_id };
        let find = search::find(
            db,
            &self.state.search,
            user_id,
            query,
            &scope,
            after,
            limit + 1,
        );
        let mut found = tokio::time::timeout(SEARCH_TIME, find)
            .await
            .map_err(|_| "The search took too long; try again".to_string())?
            .map_err(internal)?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next_cursor = more
            .then(|| found.last().map(|found| found.id.to_string()))
            .flatten();
        let ids: Vec<i64> = found.iter().map(|found| found.id).collect();
        let shown = readable_among(db, user_id, reads, ids, false)
            .await
            .map_err(internal)?;
        let mut shown: HashMap<i64, Shown> =
            shown.into_iter().map(|shown| (shown.id, shown)).collect();
        let entries = found
            .into_iter()
            .filter_map(|found| {
                let shown = shown.remove(&found.id)?;
                let summary = shown.summary;
                let highlight = if shown.rewritten {
                    search::personalized_highlight(
                        query,
                        summary.title.as_deref(),
                        summary.excerpt.as_deref(),
                        None,
                    )
                } else {
                    found.highlight
                };
                Some(Found {
                    summary,
                    snippet: highlight.snippet.map(|pieces| pieces.concat()),
                })
            })
            .collect();
        Ok(Json(FoundEntries {
            entries,
            next_cursor,
        }))
    }

    /// One entry of a feed or inbox with its text, as plain text a piece at a time; reading it does not mark it read.
    #[tool(annotations(read_only_hint = true))]
    async fn get_entry(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GetEntry>,
    ) -> ToolResult<EntryText> {
        let (db, principal) = (&self.state.db, principal(&parts));
        let id = id::parse(&args.id).ok_or(ENTRY_NOT_FOUND)?;
        let reads = Reads::of(principal);
        let shown = readable_among(db, &principal.user_id, reads, vec![id], true)
            .await
            .map_err(internal)?
            .pop()
            .ok_or(ENTRY_NOT_FOUND)?;
        let text = shown.text();
        let offset = args.offset.unwrap_or(0);
        let content: String = text.chars().skip(offset).take(TEXT_PAGE).collect();
        let next = offset + TEXT_PAGE;
        Ok(Json(EntryText {
            summary: shown.summary,
            content,
            next_offset: (next < text.chars().count()).then_some(next),
        }))
    }

    /// A page of the entries the user opened in the reader lately, last opened first.
    #[tool(annotations(read_only_hint = true))]
    async fn list_recent_reads(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<ListRecentReads>,
    ) -> ToolResult<OpenedEntries> {
        let (db, user_id) = (&self.state.db, &principal(&parts).user_id);
        let limit = page_size(args.limit);
        let cursor = args.cursor.as_deref().map(Cursor::parse).transpose()?;
        let mut params = Params(vec![user_id.clone().into()]);
        let time = "h.opened_at";
        let clauses = "JOIN reading_history h ON h.user_id = $1 AND h.entry_id = e.id ".to_string()
            + &paginated(VISIBLE, time, cursor.as_ref(), &mut params, limit);
        let shown = shown(db, user_id, &clauses, time, params, false)
            .await
            .map_err(internal)?;
        let (shown, next_cursor) = page(shown, limit);
        let entries = shown
            .into_iter()
            .map(|shown| Opened {
                opened_at: iso(shown.time),
                summary: shown.summary,
            })
            .collect();
        Ok(Json(OpenedEntries {
            entries,
            next_cursor,
        }))
    }

    /// Adds an entry for the user to read to one of their inboxes, unread and with the token's name as its author.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = false
    ))]
    async fn add_to_inbox(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<AddToInbox>,
    ) -> ToolResult<Added> {
        let principal = principal(&parts);
        let title = args.title.trim();
        if title.is_empty() {
            return Err("The title is empty".into());
        }
        let handle = match args.inbox {
            Some(handle) if principal.inboxes.contains(&handle) => handle,
            None if principal.inboxes.len() == 1 => principal.inboxes[0].clone(),
            _ => {
                let inboxes = principal.inboxes.join(", ");
                return Err(format!("Name an inbox the token may add to: {inboxes}"));
            }
        };
        let inbox = inbox::Entity::find_by_id(handle.as_str())
            .one(&self.state.db)
            .await
            .map_err(internal)?
            .ok_or("No such inbox")?;
        let content = args.content.as_deref().map(markdown_to_html);
        let description = content.as_deref().and_then(parse::describe);
        let text = [Some(title), description.as_deref()].into_iter().flatten();
        let entry = NewEntry {
            guid: id::next_id().to_string(),
            published_at: Utc::now(),
            title: Some(title.into()),
            url: args.url,
            language: language::detect(&text.collect::<Vec<_>>().join(" ")),
            description,
            content,
            author: Some(principal.name.clone()),
            ..Default::default()
        };
        deliver(&self.state, &inbox, entry)
            .await
            .map_err(|err| internal(err.message))?;
        Ok(Json(Added { inbox: handle }))
    }
}
