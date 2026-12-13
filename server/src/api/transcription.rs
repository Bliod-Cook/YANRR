use axum::{Json, extract::State};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    error::{ApiError, ApiJson, ApiQuery, ApiResult, ExceptionCode},
    response::ok,
    session::AuthUser,
};
use crate::{
    AppState, id,
    transcription::{AUDIO_VIEW, enqueue, source_hash},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    entry_id: String,
    #[serde(default)]
    retry: bool,
}

pub async fn get(
    State(state): State<AppState>,
    user: AuthUser,
    ApiQuery(request): ApiQuery<Request>,
) -> ApiResult<Json<Value>> {
    transcription(&state, user, request, false).await
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(request): ApiJson<Request>,
) -> ApiResult<Json<Value>> {
    transcription(&state, user, request, true).await
}

/// An entry can be previewed without a subscription. Neither that nor a collection grants access to paid work.
async fn transcription(
    state: &AppState,
    user: AuthUser,
    request: Request,
    create: bool,
) -> ApiResult<Json<Value>> {
    let config = state.config.transcription.as_ref().ok_or_else(|| {
        ApiError::new(
            ExceptionCode::MissingConfiguration,
            "Transcription is not configured",
        )
    })?;
    let id = id::parse(&request.entry_id).ok_or_else(ApiError::entry_not_found)?;
    let row = state
        .db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT e.attachments FROM entries e JOIN subscriptions s ON s.feed_id = e.feed_id
             WHERE e.id = $1 AND s.user_id = $2 AND s.view = $3 AND NOT EXISTS (
                SELECT FROM blocked_entries b WHERE b.user_id = $2 AND b.entry_id = e.id)",
            [id.into(), user.id.into(), AUDIO_VIEW.into()],
        ))
        .await?
        .ok_or_else(ApiError::entry_not_found)?;
    let attachments: Option<Value> = row.try_get("", "attachments")?;
    let Some(hash) = source_hash(attachments.as_ref()) else {
        if create {
            return Err(ApiError::entry_not_found());
        }
        return Ok(ok(json!({"status":"unsupported"})));
    };
    if create {
        enqueue(&state.db, config, [(id, hash.clone())], request.retry).await?;
    }
    let row = state
        .db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT status, result FROM transcriptions WHERE entry_id = $1 AND source_hash = $2",
            [id.into(), hash.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(ok(Value::Null));
    };
    let status: String = row.try_get("", "status")?;
    Ok(ok(match status.as_str() {
        "speakers_queued" | "identifying" => {
            let mut result: Value = row.try_get("", "result")?;
            result["speakersPending"] = json!(true);
            result
        }
        "completed" => row.try_get::<Value>("", "result")?,
        "failed" | "uncertain" => json!({"status":status}),
        _ => json!({"status":"processing"}),
    }))
}
