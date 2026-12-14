//! The bearer tokens of the MCP server, which users issue, change and revoke.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::{Json, extract::State};
use chrono::{TimeDelta, Utc};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::{Set, Unchanged},
    ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, TransactionTrait,
    sea_query::Expr,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    super::{
        error::{ApiError, ApiJson, ApiResult, ExceptionCode},
        response::{done, ok},
        session::AuthUser,
    },
    enabled,
};
use crate::{
    AppState,
    entity::{inbox, mcp_token, mcp_token_inbox},
    id,
    time::iso,
};

/// What a token lets an agent read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Feeds,
    /// Entries of the feeds the user follows or starred.
    Entries,
    History,
}

impl Scope {
    const ALL: [Self; 3] = [Self::Feeds, Self::Entries, Self::History];

    pub fn name(self) -> &'static str {
        match self {
            Self::Feeds => "feeds:read",
            Self::Entries => "entries:read",
            Self::History => "history:read",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.name() == name)
    }
}

#[derive(
    Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Read,
    Add,
    Edit,
}

type Grants = BTreeMap<String, BTreeSet<Permission>>;

/// The user an MCP request acts for, and what their token lets it do.
#[derive(Clone, Debug)]
pub struct Principal {
    pub user_id: String,
    /// The token's name, which the entries it adds carry as their author.
    pub name: String,
    pub scopes: Vec<Scope>,
    pub inbox_permissions: Grants,
}

impl Principal {
    pub fn handles(&self, permission: Permission) -> impl Iterator<Item = &String> {
        self.inbox_permissions
            .iter()
            .filter(move |(_, grants)| grants.contains(&permission))
            .map(|(handle, _)| handle)
    }
}

/// How stale a token's last use may be before a request notes it again.
const USE_PRECISION: TimeDelta = TimeDelta::minutes(15);

fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// A new token: 256 random bits.
fn generate() -> String {
    let bytes: [u8; 32] = rand::random();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("yanrr_{hex}")
}

/// Permissions by token and inbox.
async fn granted(
    db: &impl ConnectionTrait,
    ids: impl IntoIterator<Item = i64>,
) -> Result<HashMap<i64, Grants>, DbErr> {
    let rows = mcp_token_inbox::Entity::find()
        .filter(mcp_token_inbox::Column::TokenId.is_in(ids))
        .order_by_asc(mcp_token_inbox::Column::InboxHandle)
        .all(db)
        .await?;
    let mut granted: HashMap<i64, Grants> = HashMap::new();
    for row in rows {
        let permissions = [
            (Permission::Read, row.can_read),
            (Permission::Add, row.can_add),
            (Permission::Edit, row.can_edit),
        ]
        .into_iter()
        .filter_map(|(permission, allowed)| allowed.then_some(permission))
        .collect();
        granted
            .entry(row.token_id)
            .or_default()
            .insert(row.inbox_handle, permissions);
    }
    Ok(granted)
}

/// Who `token` acts for, noting that it was used; `None` when it was never issued or is revoked.
pub(super) async fn principal(
    db: &DatabaseConnection,
    token: &str,
) -> Result<Option<Principal>, DbErr> {
    let Some(row) = mcp_token::Entity::find()
        .filter(mcp_token::Column::TokenHash.eq(hash(token)))
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    let now = Utc::now();
    if row
        .last_used_at
        .is_none_or(|used| now - used > USE_PRECISION)
    {
        mcp_token::Entity::update_many()
            .col_expr(mcp_token::Column::LastUsedAt, Expr::value(now))
            .filter(mcp_token::Column::Id.eq(row.id))
            .exec(db)
            .await?;
    }
    let scopes = row.scopes.iter().filter_map(|name| Scope::parse(name));
    let inboxes = granted(db, [row.id]).await?.remove(&row.id);
    Ok(Some(Principal {
        user_id: row.user_id,
        name: row.name,
        scopes: scopes.collect(),
        inbox_permissions: inboxes.unwrap_or_default(),
    }))
}

/// A token as its owner sees it, which never includes the token itself.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Issued {
    id: String,
    name: String,
    scopes: Vec<String>,
    inbox_permissions: Grants,
    created_at: String,
    last_used_at: Option<String>,
}

impl Issued {
    fn new(row: mcp_token::Model, inbox_permissions: Grants) -> Self {
        Self {
            id: row.id.to_string(),
            name: row.name,
            scopes: row.scopes,
            inbox_permissions,
            created_at: iso(row.created_at),
            last_used_at: row.last_used_at.map(iso),
        }
    }
}

/// `GET /mcp/tokens`: the user's tokens, oldest first.
pub async fn list(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    enabled(&state)?;
    let rows = mcp_token::Entity::find()
        .filter(mcp_token::Column::UserId.eq(user.id))
        .order_by_asc(mcp_token::Column::CreatedAt)
        .all(&state.db)
        .await?;
    let mut granted = granted(&state.db, rows.iter().map(|row| row.id)).await?;
    let issued: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let inboxes = granted.remove(&row.id).unwrap_or_default();
            Issued::new(row, inboxes)
        })
        .collect();
    Ok(ok(issued))
}

/// What a token may do, as its owner asks for it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permissions {
    scopes: Vec<String>,
    #[serde(default)]
    inbox_permissions: Grants,
}

impl Permissions {
    /// The scope names and inbox handles asked for, sorted and without repeats, once checked: the scopes exist, the
    /// inboxes are `user_id`'s, and there is at least one of either.
    async fn check(
        self,
        db: &impl ConnectionTrait,
        user_id: &str,
    ) -> ApiResult<(Vec<String>, Grants)> {
        let mut scopes = self
            .scopes
            .iter()
            .map(|name| {
                Scope::parse(name)
                    .ok_or_else(|| ApiError::validation(format!("Unknown scope {name}")))
            })
            .collect::<ApiResult<Vec<_>>>()?;
        scopes.sort();
        scopes.dedup();
        let mut inboxes = self.inbox_permissions;
        inboxes.retain(|_, permissions| !permissions.is_empty());
        for permissions in inboxes.values() {
            if permissions.contains(&Permission::Edit) && !permissions.contains(&Permission::Read) {
                return Err(ApiError::validation(
                    "Editing requires read permission".into(),
                ));
            }
        }
        if scopes.is_empty() && inboxes.is_empty() {
            return Err(ApiError::validation(
                "A token needs a scope or an inbox".into(),
            ));
        }
        let owned = inbox::Entity::find()
            .filter(inbox::Column::UserId.eq(user_id))
            .filter(inbox::Column::Handle.is_in(inboxes.keys().cloned()))
            .count(db)
            .await?;
        if owned != inboxes.len() as u64 {
            return Err(ApiError::validation("Unknown inbox".into()));
        }
        let scopes = scopes.iter().map(|scope| scope.name().into()).collect();
        Ok((scopes, inboxes))
    }
}

async fn grant(db: &impl ConnectionTrait, id: i64, inboxes: &Grants) -> Result<(), DbErr> {
    let rows = inboxes
        .iter()
        .map(|(handle, permissions)| mcp_token_inbox::ActiveModel {
            token_id: Set(id),
            inbox_handle: Set(handle.clone()),
            can_read: Set(permissions.contains(&Permission::Read)),
            can_add: Set(permissions.contains(&Permission::Add)),
            can_edit: Set(permissions.contains(&Permission::Edit)),
        });
    mcp_token_inbox::Entity::insert_many(rows)
        .exec_without_returning(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct CreateBody {
    name: String,
    #[serde(flatten)]
    permissions: Permissions,
}

/// `POST /mcp/tokens`: answers the token itself, which is shown this once.
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<CreateBody>,
) -> ApiResult<Json<Value>> {
    enabled(&state)?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::validation("A token needs a name".into()));
    }
    let txn = state.db.begin().await?;
    let (scopes, inboxes) = body.permissions.check(&txn, &user.id).await?;
    let token = generate();
    let row = mcp_token::ActiveModel {
        id: Set(id::next_id()),
        user_id: Set(user.id),
        name: Set(name.into()),
        token_hash: Set(hash(&token)),
        scopes: Set(scopes),
        created_at: Set(Utc::now()),
        last_used_at: Set(None),
    };
    let row = mcp_token::Entity::insert(row)
        .exec_with_returning(&txn)
        .await?;
    grant(&txn, row.id, &inboxes).await?;
    txn.commit().await?;
    let mut issued = json!(Issued::new(row, inboxes));
    issued["token"] = token.into();
    Ok(ok(issued))
}

#[derive(Deserialize)]
pub struct UpdateBody {
    id: String,
    #[serde(flatten)]
    permissions: Permissions,
}

/// `PUT /mcp/tokens`: replaces what one of the user's tokens may do.
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<UpdateBody>,
) -> ApiResult<Json<Value>> {
    enabled(&state)?;
    let not_found = || ApiError::new(ExceptionCode::NotFound, "Token not found");
    let id = id::parse(&body.id).ok_or_else(not_found)?;
    let txn = state.db.begin().await?;
    mcp_token::Entity::find_by_id(id)
        .filter(mcp_token::Column::UserId.eq(&user.id))
        .one(&txn)
        .await?
        .ok_or_else(not_found)?;
    let (scopes, inboxes) = body.permissions.check(&txn, &user.id).await?;
    mcp_token::ActiveModel {
        id: Unchanged(id),
        scopes: Set(scopes),
        ..Default::default()
    }
    .update(&txn)
    .await?;
    mcp_token_inbox::Entity::delete_many()
        .filter(mcp_token_inbox::Column::TokenId.eq(id))
        .exec(&txn)
        .await?;
    grant(&txn, id, &inboxes).await?;
    txn.commit().await?;
    Ok(done())
}

#[derive(Deserialize)]
pub struct DeleteBody {
    id: String,
}

/// `DELETE /mcp/tokens`: revokes one of the user's tokens.
pub async fn delete(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<DeleteBody>,
) -> ApiResult<Json<Value>> {
    enabled(&state)?;
    if let Some(id) = id::parse(&body.id) {
        mcp_token::Entity::delete_many()
            .filter(mcp_token::Column::UserId.eq(user.id))
            .filter(mcp_token::Column::Id.eq(id))
            .exec(&state.db)
            .await?;
    }
    Ok(done())
}
