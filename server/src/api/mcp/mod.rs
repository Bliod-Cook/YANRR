//! The MCP server at `/api/mcp`: tools for an agent to read what a user follows and add entries to their inboxes,
//! reached with a bearer token the user issued. Only the token authenticates, never a session cookie, and what it
//! may do decides which tools there are.

mod articles;
pub(super) mod history;
pub(super) mod tokens;
mod tools;

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext},
    model::{CallToolRequestParams, CallToolResponse, ListToolsResult, PaginatedRequestParams},
    service::RequestContext,
    tool_handler,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};

use self::tokens::{Permission, Principal, Scope};
use super::error::{ApiError, ApiResult, ExceptionCode};
use crate::AppState;

/// Entries the tools show: of a feed the user follows or starred by them, and not blocked; a condition on
/// [`super::entries::TIMELINE`].
const VISIBLE: &str = "(s.feed_id IS NOT NULL OR c.entry_id IS NOT NULL) AND b.entry_id IS NULL";

/// Refuses requests while the server is configured without MCP.
fn enabled(state: &AppState) -> ApiResult<()> {
    match state.config.mcp.enabled {
        true => Ok(()),
        false => Err(ApiError::new(
            ExceptionCode::MissingConfiguration,
            "MCP is not enabled",
        )),
    }
}

/// `/api/mcp`, served statelessly: each request is authenticated on its own and answered with JSON.
pub fn router(state: &AppState) -> Router<AppState> {
    let server = Server::new(state.clone());
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        // Host checks keep rebound browser pages away from servers that trust whoever reaches them; this one trusts
        // bearer tokens only, and reverse proxies often pass on a `Host` of their own.
        .disable_allowed_hosts();
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(NeverSessionManager::default()),
        config,
    );
    Router::new()
        .route_service("/api/mcp", service)
        .route("/api/inboxes/entries", axum::routing::post(articles::post))
        .route(
            "/api/inboxes/entries/{id}",
            axum::routing::get(articles::get).patch(articles::patch),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate))
}

/// Lets through requests with a valid bearer token, carrying its [`Principal`].
async fn authenticate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let principal = match token {
        Some(token) => tokens::principal(&state.db, token).await,
        None => Ok(None),
    };
    match principal {
        Ok(Some(principal)) => {
            request.extensions_mut().insert(principal);
            next.run(request).await
        }
        Ok(None) => {
            let mut response = ApiError::unauthorized().into_response();
            let challenge = HeaderValue::from_static("Bearer");
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, challenge);
            response
        }
        Err(err) => ApiError::from(err).into_response(),
    }
}

/// The principal [`authenticate`] let through.
fn principal(parts: &Parts) -> &Principal {
    parts
        .extensions
        .get()
        .expect("MCP requests are authenticated first")
}

fn principal_of(context: &RequestContext<RoleServer>) -> Result<&Principal, ErrorData> {
    context
        .extensions
        .get::<Parts>()
        .map(principal)
        .ok_or_else(|| ErrorData::internal_error("The request has no HTTP parts", None))
}

/// What a tool needs the token to allow.
enum Need {
    /// Any of these scopes.
    Scope(&'static [Scope]),
    Entries,
    Inbox(Option<Permission>),
}

fn need_of(tool: &str) -> Option<Need> {
    match tool {
        "list_feeds" => Some(Need::Scope(&[Scope::Feeds])),
        "list_entries" | "search_entries" | "get_entry" => Some(Need::Entries),
        "list_recent_reads" => Some(Need::Scope(&[Scope::History])),
        "list_inboxes" => Some(Need::Inbox(None)),
        "add_to_inbox" => Some(Need::Inbox(Some(Permission::Add))),
        "update_inbox_entry" => Some(Need::Inbox(Some(Permission::Edit))),
        _ => None,
    }
}

/// Why a token with none of `scopes` may not do something.
fn lacks(scopes: &[Scope]) -> String {
    let names: Vec<_> = scopes.iter().map(|scope| scope.name()).collect();
    format!("The token lacks the {} scope", names.join(" or "))
}

/// Why `principal` may not use a tool that needs `need`; `None` when it may.
fn refusal(principal: &Principal, need: Need) -> Option<String> {
    match need {
        Need::Scope(scopes) if !scopes.iter().any(|scope| principal.scopes.contains(scope)) => {
            Some(lacks(scopes))
        }
        Need::Entries
            if !principal.scopes.contains(&Scope::Entries)
                && principal.handles(Permission::Read).next().is_none() =>
        {
            Some("The token needs entries:read or a readable inbox".into())
        }
        Need::Inbox(None) if principal.inbox_permissions.is_empty() => {
            Some("No inbox permissions".into())
        }
        Need::Inbox(Some(permission)) if principal.handles(permission).next().is_none() => {
            Some("Missing inbox permission".into())
        }
        _ => None,
    }
}

#[derive(Clone)]
struct Server {
    state: AppState,
    tools: ToolRouter<Self>,
}

impl Server {
    fn new(state: AppState) -> Self {
        Self {
            state,
            tools: Self::tool_router(),
        }
    }
}

#[tool_handler(
    router = self.tools,
    name = "yanrr",
    instructions = "The user's RSS reader: the feeds they follow, their entries and those of their inboxes, a search \
        of them, what the user opened lately, and inboxes with individual read, add and edit permissions. List them with list_inboxes. \
        Pass a page's nextCursor back for the next one."
)]
impl ServerHandler for Server {
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let principal = principal_of(&context)?;
        let tools = self
            .tools
            .list_all()
            .into_iter()
            .filter(|tool| {
                need_of(&tool.name).is_some_and(|need| refusal(principal, need).is_none())
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let principal = principal_of(&context)?;
        let need = need_of(&request.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        match refusal(principal, need) {
            Some(reason) => Err(ErrorData::invalid_request(reason, None)),
            None => {
                self.tools
                    .call(ToolCallContext::new(self, request, context))
                    .await
            }
        }
    }
}
