mod actions;
mod ai;
mod categories;
mod collections;
mod discover;
pub mod entries;
mod error;
mod feeds;
mod icons;
mod image_proxy;
mod inboxes;
mod mcp;
mod messaging;
mod opml;
mod reads;
mod response;
mod session;
mod settings;
mod status;
mod subscriptions;
mod sync;
mod transcription;

use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, patch, post},
};
use better_auth::integrations::axum::AxumIntegration;

use self::error::{ApiError, ExceptionCode};
pub use self::mcp::router as mcp_router;
use crate::{AppState, auth::Auth};

/// The route that streams a line per translated entry as the model answers. It stays out of [`router`] so that
/// the caller can leave it uncompressed: an encoder holds lines back until its buffer fills.
pub fn translation_router() -> Router<AppState> {
    Router::new().route("/api/ai/translation/batch", post(ai::translate_batch))
}

pub fn router(auth: Arc<Auth>) -> Router<AppState> {
    Router::new()
        .route("/status/configs", get(status::configs))
        .route("/actions", get(actions::get).put(actions::put))
        .route("/ai/summary", get(ai::summary))
        .route(
            "/categories",
            patch(categories::update).delete(categories::delete),
        )
        .route(
            "/collections",
            post(collections::collect).delete(collections::uncollect),
        )
        .route("/discover", post(discover::discover))
        .route("/discover/rsshub", get(discover::rsshub))
        .route("/discover/rsshub/route", get(discover::rsshub_route))
        .route("/entries", get(entries::get).post(entries::timeline))
        .route(
            "/entries/inbox",
            get(entries::get_inbox_entry)
                .post(entries::timeline)
                .delete(entries::delete_inbox_entry),
        )
        .route("/entries/inbox/seen", post(entries::seen_inbox_revision))
        .route("/entries/stream", post(entries::stream))
        .route(
            "/entries/transcription",
            get(transcription::get).post(transcription::create),
        )
        .route("/entries/readability", get(entries::readability))
        .route("/feeds", get(feeds::get))
        .route("/feeds/refresh", get(feeds::refresh))
        .route("/icons/{host}", get(icons::get))
        .route("/image-proxy", get(image_proxy::get))
        .route(
            "/inboxes",
            get(inboxes::get)
                .post(inboxes::create)
                .put(inboxes::update)
                .delete(inboxes::delete),
        )
        .route(
            "/inboxes/email",
            post(inboxes::email).layer(DefaultBodyLimit::max(inboxes::EMAIL_BODY_LIMIT)),
        )
        .route("/inboxes/list", get(inboxes::list))
        .route("/inboxes/webhook", post(inboxes::webhook))
        .route(
            "/messaging",
            get(messaging::list)
                .post(messaging::create)
                .delete(messaging::delete),
        )
        .route(
            "/messaging/test",
            get(messaging::test).post(messaging::test_device),
        )
        .route(
            "/mcp/tokens",
            get(mcp::tokens::list)
                .post(mcp::tokens::create)
                .put(mcp::tokens::update)
                .delete(mcp::tokens::delete),
        )
        .route(
            "/reads",
            get(reads::counts)
                .post(reads::mark_read)
                .delete(reads::mark_unread),
        )
        .route("/reads/all", post(reads::mark_all_read))
        .route("/reads/total-count", get(reads::total))
        .route("/reading-history", post(mcp::history::opened))
        .route("/settings", get(settings::get))
        .route("/settings/{tab}", patch(settings::update))
        .route(
            "/subscriptions",
            get(subscriptions::list)
                .post(subscriptions::create)
                .patch(subscriptions::update)
                .delete(subscriptions::delete),
        )
        .route("/subscriptions/batch", patch(subscriptions::update_batch))
        .route("/subscriptions/parse-opml", post(opml::parse))
        .route("/subscriptions/import", post(opml::import))
        .route("/subscriptions/export", get(opml::export))
        .route("/sync/state", get(sync::state))
        .route("/sync/delta", get(sync::delta))
        .nest("/better-auth", auth.axum_router_with_state())
        .fallback(async || ApiError::new(ExceptionCode::NotFound, "Not found"))
}
