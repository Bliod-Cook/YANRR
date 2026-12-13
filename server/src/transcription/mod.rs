//! Paid transcription work belongs to the episode, not the client that opened it.
pub mod protocol;
mod sentences;
mod speakers;

use std::time::Duration;

use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbBackend, DbErr, FromQueryResult, Statement};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use self::protocol::{Failure, Job, Status, Submission};
use crate::{AppState, config::TranscriptionConfig};

pub(crate) const AUDIO_VIEW: i16 = 4;

/// Use the same enclosure as the player; never fall through to the episode's web page.
fn audio_url(attachments: &Value) -> Option<&str> {
    attachments.as_array()?.iter().find(|a| {
        a["mime_type"]
            .as_str()
            .is_some_and(|mime| mime.starts_with("audio/"))
            && a["url"].as_str().is_some_and(|url| !url.is_empty())
    })?["url"]
        .as_str()
        .filter(|url| protocol::public_audio(url))
}

pub(crate) fn source_hash(attachments: Option<&Value>) -> Option<Vec<u8>> {
    attachments
        .and_then(audio_url)
        .map(|url| Sha256::digest(url).to_vec())
}

/// A refresh and a manual request share the same queue. Only an explicit retry may resubmit a paid job.
pub(crate) async fn enqueue(
    db: &impl ConnectionTrait,
    config: &TranscriptionConfig,
    jobs: impl IntoIterator<Item = (i64, Vec<u8>)>,
    retry: bool,
) -> Result<(), DbErr> {
    let (ids, hashes): (Vec<_>, Vec<_>) = jobs.into_iter().unzip();
    if ids.is_empty() {
        return Ok(());
    }
    let insert = "INSERT INTO transcriptions (entry_id, source_hash, endpoint_hash, status)
        SELECT *, $3, 'queued' FROM unnest($1::bigint[], $2::bytea[])
        ON CONFLICT (entry_id, source_hash) DO UPDATE
        SET status = 'queued', started_at = now(), due_at = now(),
            endpoint_hash = excluded.endpoint_hash, remote_id = NULL
        WHERE $4 AND transcriptions.status IN ('failed', 'uncertain')";
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        insert,
        [
            ids.into(),
            hashes.into(),
            endpoint_hash(config).into(),
            retry.into(),
        ],
    ))
    .await?;
    Ok(())
}

fn endpoint_hash(config: &TranscriptionConfig) -> Vec<u8> {
    Sha256::digest(config.base_url.trim_end_matches('/')).to_vec()
}

#[derive(FromQueryResult)]
struct Task {
    entry_id: i64,
    source_hash: Vec<u8>,
    endpoint_hash: Vec<u8>,
    status: String,
    remote_id: Option<String>,
    attachments: Option<Value>,
    result: Option<Value>,
    notes: Option<String>,
    expired: bool,
    lease: DateTime<Utc>,
}

enum Outcome {
    Poll,
    RetryAfter(Duration),
    Completed(Value),
    Failed,
    Uncertain,
}

async fn advance(state: &AppState, config: &TranscriptionConfig, task: &mut Task) -> Outcome {
    // A reclaimed submission may already have been billed. Never replay it.
    if task.status == "submitting" || task.endpoint_hash != endpoint_hash(config) {
        return Outcome::Uncertain;
    }
    if task.expired {
        return if task.status == "queued" {
            Outcome::Failed
        } else {
            Outcome::Uncertain
        };
    }
    let base = format!("{}/v2/transcript", config.base_url.trim_end_matches('/'));
    let request = if let Some(id) = &task.remote_id {
        state.http.get(format!("{base}/{id}"))
    } else {
        let Some(url) = task.attachments.as_ref().and_then(audio_url) else {
            return Outcome::Failed;
        };
        if Sha256::digest(url)[..] != task.source_hash {
            return Outcome::Failed;
        }
        state.http.post(base).json(&Submission {
            audio_url: url.into(),
            speaker_labels: true,
            language_detection: true,
        })
    };
    let Job { id, state: status } = match protocol::send(request, config.api_key.as_deref()).await {
        Ok(job) => job,
        Err(Failure::RetryAfter(delay)) => return Outcome::RetryAfter(delay),
        Err(Failure::Rejected | Failure::Missing) if task.remote_id.is_none() => {
            return Outcome::Failed;
        }
        Err(Failure::Missing) => return Outcome::Uncertain,
        Err(_) if task.remote_id.is_some() => return Outcome::Poll,
        Err(_) => return Outcome::Uncertain,
    };
    if task
        .remote_id
        .as_ref()
        .is_some_and(|expected| expected != &id)
    {
        return Outcome::Uncertain;
    }
    // Retain the ID for reconciliation, including an immediate terminal POST response.
    task.remote_id = Some(id);
    match status {
        Status::Queued | Status::Processing => Outcome::Poll,
        Status::Error { uncertain: true } => Outcome::Uncertain,
        Status::Error { uncertain: false } => Outcome::Failed,
        Status::Completed {
            audio_duration,
            language_code,
            utterances,
        } => {
            if audio_duration < 0.0
                || utterances
                    .iter()
                    .any(|u| u.start > u.end || u.speaker.trim().is_empty())
            {
                return Outcome::Failed;
            }
            let segments: Vec<_> = utterances
                .into_iter()
                .flat_map(sentences::segments)
                .collect();
            Outcome::Completed(json!({
                "status": "completed",
                "language": language_code,
                "durationMs": (audio_duration * 1000.0).round() as u64,
                "segments": segments,
            }))
        }
    }
}

/// Claim one due task without holding a database connection across a network call. The lease exceeds the HTTP
/// timeout and fences late workers. Only unaccepted work may use a new endpoint.
pub async fn run_next(state: &AppState) -> Result<bool, DbErr> {
    let Some(config) = &state.config.transcription else {
        return Ok(false);
    };
    let claim = "WITH next AS (
        SELECT entry_id, source_hash, status FROM transcriptions WHERE due_at <= now()
        ORDER BY due_at LIMIT 1 FOR UPDATE SKIP LOCKED
    ) UPDATE transcriptions t SET due_at = now() + interval '90 seconds',
        endpoint_hash = CASE WHEN next.status = 'queued' THEN $1 ELSE t.endpoint_hash END,
        status = CASE next.status WHEN 'queued' THEN 'submitting'
            WHEN 'speakers_queued' THEN 'identifying' ELSE next.status END
    FROM next, entries e
    WHERE t.entry_id = next.entry_id AND t.source_hash = next.source_hash AND e.id = t.entry_id
    RETURNING t.entry_id, t.source_hash, t.endpoint_hash, next.status, t.remote_id, e.attachments,
        CASE WHEN next.status = 'speakers_queued' THEN t.result END AS result,
        CASE WHEN next.status = 'speakers_queued' THEN
            concat_ws(' ', e.title, coalesce(nullif(e.content, ''), e.description)) END AS notes,
        t.started_at <= now() - interval '24 hours' AS expired, t.due_at AS lease";
    let Some(mut task) = Task::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        claim,
        [endpoint_hash(config).into()],
    ))
    .one(&state.db)
    .await?
    else {
        return Ok(false);
    };
    // The transcript is already readable. A reclaimed AI request must not repeat either paid call.
    if matches!(task.status.as_str(), "speakers_queued" | "identifying") {
        let mut update = json!({});
        if config.identify_speakers
            && source_hash(task.attachments.as_ref()).as_ref() == Some(&task.source_hash)
            && let (Some(ai), Some(result), Some(notes)) =
                (&state.config.ai, &task.result, &task.notes)
            && let Some(names) = speakers::identify(state, ai, notes, result).await
        {
            update["speakers"] = names;
        }
        state.db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE transcriptions SET status = 'completed', due_at = NULL, result = result || $4::jsonb
             WHERE entry_id = $1 AND source_hash = $2 AND due_at = $3",
            [task.entry_id.into(), task.source_hash.into(), task.lease.into(), update.into()],
        )).await?;
        return Ok(true);
    }
    let (status, delay, result) = match advance(state, config, &mut task).await {
        Outcome::Poll => ("processing", None, None),
        // Use the pre-claim state: a throttled GET must remain a GET, never a new POST.
        Outcome::RetryAfter(delay) => (task.status.as_str(), Some(delay.as_secs() as i32), None),
        Outcome::Completed(data)
            if config.identify_speakers
                && state.config.ai.is_some()
                && data["segments"].as_array().is_some_and(|s| !s.is_empty()) =>
        {
            ("speakers_queued", None, Some(data))
        }
        Outcome::Completed(data) => ("completed", None, Some(data)),
        Outcome::Failed => ("failed", None, None),
        Outcome::Uncertain => ("uncertain", None, None),
    };
    state
        .db
        .execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE transcriptions SET status = $4, remote_id = $5, result = $6,
                due_at = CASE
                    WHEN $4 = 'speakers_queued' THEN now()
                    WHEN $7::int IS NOT NULL THEN LEAST(started_at + interval '24 hours',
                        now() + $7 * interval '1 second')
                    WHEN $4 = 'processing' THEN now() +
                        CASE WHEN started_at > now() - interval '1 minute'
                        THEN interval '3 seconds' ELSE interval '30 seconds' END END
             WHERE entry_id = $1 AND source_hash = $2 AND due_at = $3",
            [
                task.entry_id.into(),
                task.source_hash.into(),
                task.lease.into(),
                status.into(),
                task.remote_id.into(),
                result.into(),
                delay.into(),
            ],
        ))
        .await?;
    Ok(true)
}

pub fn spawn(state: AppState) {
    if state.config.transcription.is_none() {
        return;
    }
    tokio::spawn(async move {
        loop {
            match run_next(&state).await {
                Ok(true) => continue,
                Ok(false) => (),
                Err(err) => tracing::error!("transcription queue: {err}"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}
