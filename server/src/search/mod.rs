//! Full-text search of entries: an index of candidate terms, with PostgreSQL deciding what a user may see.

pub(crate) mod index;
pub(crate) mod text;

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fs,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use chrono::{DateTime, Utc};
use rayon::prelude::*;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, DbErr, FromQueryResult, Statement,
    TransactionTrait,
};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, indexer::IndexWriterOptions};
use tokio::sync::Notify;

use self::index::{Entry, Fields, Key, Plan};
pub use self::{index::Within, text::Highlight};
use crate::AppState;

/// The index format; an index of another one is built anew from the database.
const VERSION: &str = "v3";
/// Queued entries indexed at a time.
const QUEUE_BATCH: usize = 500;
/// How long the indexer waits for news before looking at the queue anyway, e.g. after a crash.
const IDLE: Duration = Duration::from_secs(30);
/// Start small for ordinary pages. Each refill ranks the matches again, so widen
/// subsequent batches when the user's filters admit very few candidates.
const FIRST_BATCH: usize = 64;
const MAX_BATCH: usize = 1024;

pub struct Search {
    fields: Fields,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    queued: Notify,
}

impl Search {
    /// The index in `dir`; when it isn't there, an empty one with every stored entry queued for it, so that it is
    /// built while the server runs.
    pub async fn open(
        dir: &Path,
        db: &DatabaseConnection,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let path = dir.join(VERSION);
        if !path.exists() {
            create(dir, &path, db).await?;
        }
        let index = Index::open_in_dir(&path)?;
        let options = IndexWriterOptions::builder()
            .memory_budget_per_thread(50_000_000)
            .num_merge_threads(1)
            .build();
        Ok(Self {
            fields: Fields::new(&index.schema()),
            reader: index
                .reader_builder()
                .reload_policy(ReloadPolicy::Manual)
                .try_into()?,
            writer: Mutex::new(index.writer_with_options(options)?),
            queued: Notify::new(),
        })
    }

    /// Has the indexer index what was queued; call it once the transaction queuing entries is committed.
    pub fn wake(&self) {
        self.queued.notify_one();
    }

    /// Replaces the documents of `ids` with those of `rows`, dropping the ones whose entry is gone, and makes
    /// them searchable. A failure changes nothing and leaves the writer ready for the next try.
    fn index(&self, ids: &[i64], rows: Vec<Row>) -> tantivy::Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let found: HashSet<i64> = rows.iter().map(|row| row.id).collect();
        for id in ids.iter().filter(|id| !found.contains(id)) {
            self.fields.delete(&writer, *id as u64);
        }
        let indexed = rows
            .into_iter()
            .try_for_each(|row| self.fields.add(&writer, &row.entry()))
            .and_then(|()| writer.commit());
        if let Err(err) = indexed {
            // Also starts the writer's threads anew, should they have died.
            writer.rollback()?;
            return Err(err);
        }
        self.reader.reload()
    }
}

/// The entries a search looks among and may show, as its caller defines them.
pub trait Scope {
    /// Where in the index to look for what [`Scope::readable`] keeps, or `None` when nowhere.
    fn within(
        &self,
        db: &DatabaseConnection,
        user_id: &str,
    ) -> impl Future<Output = Result<Option<Within>, DbErr>> + Send;

    /// Of `ids`, the entries the search may show the user.
    fn readable(
        &self,
        db: &DatabaseConnection,
        user_id: &str,
        ids: &[i64],
    ) -> impl Future<Output = Result<HashSet<i64>, DbErr>> + Send;
}

/// Rebuild a result from the text the reader sees when a personal rule rewrites it.
pub fn personalized_highlight(
    keyword: &str,
    title: Option<&str>,
    description: Option<&str>,
    content: Option<&str>,
) -> Highlight {
    text::highlight(title, description, content, &text::query(keyword))
}

/// An entry a search found, and what it shows of where.
pub struct Found {
    pub id: i64,
    pub highlight: Highlight,
}

/// Up to `limit` entries a search of `scope` finds for the user that match `keyword`, in order: most terms in their
/// title first, then newest. They sort after the entry `after`; none do once it is gone or out of the scope.
pub async fn find(
    db: &DatabaseConnection,
    search: &Search,
    user_id: &str,
    keyword: &str,
    scope: &impl Scope,
    after: Option<i64>,
    limit: usize,
) -> Result<Vec<Found>, Box<dyn Error + Send + Sync>> {
    let tokens = text::query(keyword);
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let Some(within) = scope.within(db, user_id).await? else {
        return Ok(Vec::new());
    };
    let plan = Arc::new(Plan::new(&search.fields, &tokens, &within));
    let searcher = search.reader.searcher();
    let mut cursor = None;
    if let Some(id) = after {
        let (query, searcher) = (plan.clone(), searcher.clone());
        cursor = tokio::task::spawn_blocking(move || query.key(&searcher, id as u64)).await??;
        if cursor.is_none() {
            return Ok(Vec::new());
        }
    }
    let mut batch = FIRST_BATCH;
    let mut candidates = Vec::new();
    let mut found = Vec::new();
    loop {
        let (query, searcher) = (plan.clone(), searcher.clone());
        let keys =
            tokio::task::spawn_blocking(move || query.top(&searcher, cursor, batch)).await??;
        let Some(last) = keys.last() else { break };
        cursor = Some(*last);
        let ids: Vec<i64> = keys.iter().map(|key| key.id as i64).collect();
        let readable = scope.readable(db, user_id, &ids).await?;
        candidates.extend(
            keys.iter()
                .copied()
                .filter(|key| readable.contains(&(key.id as i64))),
        );
        if plan.verify {
            // Verify in page-sized batches and keep the highlights of confirmed hits.
            let mut rest = candidates.as_slice();
            while !rest.is_empty() && found.len() < limit {
                let (next, after) = rest.split_at((limit - found.len()).min(rest.len()));
                found.extend(highlighted(db, next, &tokens, true).await?);
                rest = after;
            }
            candidates.clear();
        }
        if found.len() + candidates.len() >= limit || keys.len() < batch {
            break;
        }
        batch = (batch * 4).min(MAX_BATCH);
    }
    if candidates.is_empty() {
        Ok(found)
    } else {
        candidates.truncate(limit);
        highlighted(db, &candidates, &tokens, false).await
    }
}

/// The texts of the entries `ids`, those still there.
async fn texts(
    db: &impl ConnectionTrait,
    ids: &[i64],
    titles_only: bool,
) -> Result<Vec<Row>, DbErr> {
    let fields = if titles_only {
        "title, NULL AS description, NULL AS content"
    } else {
        "title, description, content"
    };
    let statement = Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            "SELECT id, 'f' || feed_id AS source, {fields}, published_at FROM entries WHERE id = ANY($1)
             UNION ALL
             SELECT id, 'i' || inbox_handle, {fields}, published_at FROM inbox_entries WHERE id = ANY($1)"
        ),
        [ids.to_vec().into()],
    );
    Row::find_by_statement(statement).all(db).await
}

/// Highlights in candidate order, skipping vanished entries and any false positives.
async fn highlighted(
    db: &DatabaseConnection,
    keys: &[Key],
    tokens: &[text::Token],
    verify: bool,
) -> Result<Vec<Found>, Box<dyn Error + Send + Sync>> {
    let ids: Vec<_> = keys.iter().map(|key| key.id as i64).collect();
    // Keys sort by title hits first. If even the last title has every term, omit the bodies.
    let titles_only = keys
        .last()
        .is_some_and(|key| key.title as usize == tokens.len());
    let rows = texts(db, &ids, titles_only).await?;
    let mut highlights = collect_highlights(rows, tokens, verify || titles_only).await?;
    // A title may have changed since indexing. Check the full texts in that case.
    if titles_only && highlights.len() != ids.len() {
        let rows = texts(db, &ids, false).await?;
        highlights = collect_highlights(rows, tokens, verify).await?;
    }
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            Some(Found {
                id,
                highlight: highlights.remove(&id)?,
            })
        })
        .collect())
}

async fn collect_highlights(
    rows: Vec<Row>,
    tokens: &[text::Token],
    verify: bool,
) -> Result<HashMap<i64, Highlight>, tokio::task::JoinError> {
    let tokens = tokens.to_vec();
    // Entries in parallel: some have long content to read.
    tokio::task::spawn_blocking(move || {
        rows.into_par_iter()
            .filter_map(|row| {
                let highlight = text::checked_highlight(
                    row.title.as_deref(),
                    row.description.as_deref(),
                    row.content.as_deref(),
                    &tokens,
                    verify,
                )?;
                Some((row.id, highlight))
            })
            .collect()
    })
    .await
}

/// Queues entries for the index; call it in the transaction storing them.
pub(crate) async fn enqueue(db: &impl ConnectionTrait, ids: &[i64]) -> Result<(), DbErr> {
    if ids.is_empty() {
        return Ok(());
    }
    let sql = "INSERT INTO search_queue SELECT unnest($1::bigint[]) ON CONFLICT DO NOTHING";
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [ids.to_vec().into()],
    ))
    .await?;
    Ok(())
}

/// Indexes the queued entries, newest first. A batch leaves the queue in the transaction that indexes it, so that
/// it stays queued after a failure, to be merely replaced when indexed again.
///
/// Queuing an entry of the batch again, as moving it to another feed or deleting it does, waits for that transaction
/// and then queues it for the next batch rather than finding it still queued; the writer is held up until then.
pub async fn index_pending(state: &AppState) -> Result<(), Box<dyn Error + Send + Sync>> {
    let claim = format!(
        "DELETE FROM search_queue WHERE entry_id IN (
            SELECT entry_id FROM search_queue ORDER BY entry_id DESC LIMIT {QUEUE_BATCH}
        )
        RETURNING entry_id"
    );
    loop {
        let txn = state.db.begin().await?;
        let ids = txn
            .query_all_raw(Statement::from_string(DbBackend::Postgres, &claim))
            .await?
            .iter()
            .map(|row| row.try_get::<i64>("", "entry_id"))
            .collect::<Result<Vec<_>, _>>()?;
        if ids.is_empty() {
            return Ok(());
        }
        let rows = texts(&txn, &ids, false).await?;
        let search = state.search.clone();
        tokio::task::spawn_blocking(move || search.index(&ids, rows)).await??;
        txn.commit().await?;
    }
}

/// Indexes queued entries as they are stored.
pub fn spawn_indexer(state: AppState) {
    tokio::spawn(async move {
        loop {
            if let Err(err) = index_pending(&state).await {
                tracing::error!("indexing entries failed: {err}");
            }
            let _ = tokio::time::timeout(IDLE, state.search.queued.notified()).await;
        }
    });
}

/// Makes an empty index in `path`, next to it first so that an interrupted start is started over, with every stored
/// entry queued for it.
async fn create(
    dir: &Path,
    path: &Path,
    db: &DatabaseConnection,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    // Queued first, so that they stay queued should the start be interrupted once the index is there.
    let queue =
        "INSERT INTO search_queue SELECT id FROM entries UNION ALL SELECT id FROM inbox_entries
        ON CONFLICT DO NOTHING";
    db.execute_unprepared(queue).await?;
    let building = dir.join(format!("{VERSION}.building"));
    if building.exists() {
        fs::remove_dir_all(&building)?;
    }
    fs::create_dir_all(&building)?;
    Index::create_in_dir(&building, index::schema())?;
    fs::rename(&building, path)?;
    // Indexes of other formats, finished or not, are dropped; nothing else in `dir` is touched.
    for found in fs::read_dir(dir)? {
        let found = found?;
        let name = found.file_name();
        if name != VERSION && found.file_type()?.is_dir() && name.to_str().is_some_and(is_index) {
            fs::remove_dir_all(found.path())?;
        }
    }
    Ok(())
}

/// Whether `name` is that of an index folder: `v<number>`, or `v<number>.building` while being built.
fn is_index(name: &str) -> bool {
    let name = name.strip_suffix(".building").unwrap_or(name);
    name.strip_prefix('v').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// The text of an entry to index.
#[derive(FromQueryResult)]
struct Row {
    id: i64,
    source: String,
    title: Option<String>,
    description: Option<String>,
    content: Option<String>,
    published_at: DateTime<Utc>,
}

impl Row {
    fn document(&self) -> text::Document {
        text::document(
            self.title.as_deref(),
            self.description.as_deref(),
            self.content.as_deref(),
        )
    }

    fn entry(self) -> Entry {
        Entry {
            id: self.id as u64,
            published: self.published_at.timestamp_micros(),
            title: text::document(self.title.as_deref(), None, None),
            document: self.document(),
            source: self.source,
        }
    }
}
