//! Bearer-only HTTP endpoints and the same operations for MCP tools.
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use chrono::{SubsecRound, Utc};
use schemars::JsonSchema;
use sea_orm::{
    ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::tokens::{Permission, Principal};
use crate::{
    AppState,
    api::{
        error::{ApiError, ApiJson, ApiResult, ExceptionCode},
        inboxes::{NewEntry, deliver, extract_media},
        response::ok,
    },
    entity::{inbox, inbox_entry},
    fetch::{language, parse},
    id, search, sync, wire,
};

/// `markdown` as HTML, with GitHub's tables and strikethrough.
fn markdown_to_html(markdown: &str) -> String {
    use pulldown_cmark::{Options, Parser, html::push_html};
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut html = String::new();
    push_html(&mut html, Parser::new_ext(markdown, options));
    html
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AddToInbox {
    title: String,
    /// The entry's text, in Markdown.
    content: Option<String>,
    url: Option<String>,
    /// Required if multiple inboxes allow adding entries.
    inbox: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    /// Current revision, as returned by get_entry or the last successful write.
    revision: i32,
    title: Option<String>,
    /// Replaces the body with Markdown. An empty string clears it.
    content: Option<String>,
    /// An empty string removes the link.
    url: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpdateInboxEntry {
    pub entry_id: String,
    #[serde(flatten)]
    pub edit: Edit,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved {
    inbox: String,
    entry_id: String,
    revision: i32,
}

fn title(value: String) -> ApiResult<String> {
    let title = value.trim();
    if title.is_empty() {
        return Err(ApiError::validation("The title is empty".into()));
    }
    Ok(title.into())
}

pub(super) async fn add(
    state: &AppState,
    principal: &Principal,
    args: AddToInbox,
) -> ApiResult<Saved> {
    let allowed: Vec<_> = principal.handles(Permission::Add).cloned().collect();
    let handle = match args.inbox {
        Some(handle) if allowed.contains(&handle) => handle,
        None if allowed.len() == 1 => allowed[0].clone(),
        _ => {
            return Err(ApiError::new(
                ExceptionCode::InboxPermissionDenied,
                format!("Name an inbox the token may add to: {}", allowed.join(", ")),
            ));
        }
    };
    let inbox = inbox::Entity::find_by_id(&handle)
        .filter(inbox::Column::UserId.eq(&principal.user_id))
        .one(&state.db)
        .await?
        .ok_or_else(ApiError::entry_not_found)?;
    let title = title(args.title)?;
    let content = args.content.as_deref().map(markdown_to_html);
    let description = content.as_deref().and_then(parse::describe);
    let text = [Some(title.as_str()), description.as_deref()]
        .into_iter()
        .flatten();
    let entry = NewEntry {
        guid: id::next_id().to_string(),
        published_at: Utc::now(),
        language: language::detect(&text.collect::<Vec<_>>().join(" ")),
        title: Some(title),
        url: args.url,
        description,
        content,
        author: Some(principal.name.clone()),
        ..Default::default()
    };
    let id = deliver(state, &inbox, entry).await?;
    Ok(Saved {
        inbox: handle,
        entry_id: id.to_string(),
        revision: 1,
    })
}

async fn find(
    db: &impl ConnectionTrait,
    principal: &Principal,
    id: &str,
    permission: Permission,
) -> ApiResult<inbox_entry::Model> {
    let id = id::parse(id).ok_or_else(ApiError::entry_not_found)?;
    inbox_entry::Entity::find_by_id(id)
        .filter(inbox_entry::Column::InboxHandle.is_in(principal.handles(permission).cloned()))
        .filter(
            inbox_entry::Column::InboxHandle.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(inbox::Column::Handle)
                    .from(inbox::Entity)
                    .and_where(inbox::Column::UserId.eq(&principal.user_id))
                    .to_owned(),
            ),
        )
        .one(db)
        .await?
        .ok_or_else(ApiError::entry_not_found)
}

pub(super) async fn update(
    state: &AppState,
    principal: &Principal,
    entry_id: String,
    edit: Edit,
) -> ApiResult<Saved> {
    let txn = state.db.begin().await?;
    let current = find(&txn, principal, &entry_id, Permission::Edit).await?;
    if edit.title.is_none() && edit.url.is_none() && edit.content.is_none() {
        return Err(ApiError::validation(
            "Supply a title, URL or content".into(),
        ));
    }
    let mut changes = inbox_entry::ActiveModel::default();
    let next_title = edit.title.map(title).transpose()?.or(current.title);
    let next_url = edit.url.or(current.url).filter(|url| !url.is_empty());
    let mut description = current.description;
    if let Some(content) = edit.content {
        let html = markdown_to_html(&content);
        description = parse::describe(&html);
        changes.media = Set(extract_media(Some(&html), next_url.as_deref()));
        changes.description = Set(description.clone());
        changes.content = Set(Some(html));
    }
    let text = [next_title.as_deref(), description.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let revision = current.revision + 1;
    changes.title = Set(next_title);
    changes.url = Set(next_url);
    changes.language = Set(language::detect(&text));
    changes.updated_at = Set(Some(Utc::now().trunc_subsecs(3)));
    changes.revision = Set(revision);
    let result = inbox_entry::Entity::update_many()
        .set(changes)
        .filter(inbox_entry::Column::Id.eq(current.id))
        .filter(inbox_entry::Column::Revision.eq(edit.revision))
        .filter(inbox_entry::Column::Revision.eq(current.revision))
        .exec(&txn)
        .await?;
    if result.rows_affected == 0 {
        return Err(ApiError::new(
            ExceptionCode::RevisionConflict,
            "Revision conflict. Read the entry again before editing.",
        ));
    }
    search::enqueue(&txn, &[current.id]).await?;
    sync::record(
        &txn,
        vec![sync::Action {
            user_id: principal.user_id.clone(),
            model: "inbox_entry",
            model_id: Some(entry_id.clone()),
            action: "U",
            data: json!({"inboxId":current.inbox_handle,"revision":revision}),
        }],
    )
    .await?;
    txn.commit().await?;
    state.search.wake();
    Ok(Saved {
        inbox: current.inbox_handle,
        entry_id,
        revision,
    })
}

pub(super) async fn post(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    ApiJson(args): ApiJson<AddToInbox>,
) -> ApiResult<Json<Value>> {
    Ok(ok(add(&state, &principal, args).await?))
}

pub(super) async fn get(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let entry = find(&state.db, &principal, &id, Permission::Read).await?;
    Ok(ok(wire::InboxEntry::new(entry, true)))
}

pub(super) async fn patch(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
    ApiJson(edit): ApiJson<Edit>,
) -> ApiResult<Json<Value>> {
    Ok(ok(update(&state, &principal, id, edit).await?))
}
