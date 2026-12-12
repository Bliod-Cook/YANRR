mod ai;
pub mod api;
pub mod auth;
pub mod config;
pub mod entity;
pub mod fetch;
mod html;
mod icons;
mod id;
pub mod image;
pub mod image_proxy;
mod image_type;
mod migration;
pub mod opml;
mod push;
mod rsshub;
mod rules;
pub mod search;
mod subscription;
pub mod sync;
mod time;
pub mod transcription;
pub mod transcription_gateway;
mod web;
mod wire;

use std::{error::Error, sync::Arc, time::Duration};

use axum::{Router, extract::FromRef};
use log::LevelFilter;
use sea_orm::{ConnectOptions, Database, DatabaseConnection};
use sea_orm_migration::MigratorTrait;
use tower_http::compression::CompressionLayer;
use tracing_subscriber::EnvFilter;

use crate::{auth::Auth, config::Config, migration::Migrator};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub auth: Arc<Auth>,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    pub rsshub: Arc<rsshub::Catalog>,
    pub push: Option<Arc<push::Fcm>>,
    pub search: Arc<search::Search>,
    /// Measures the photos feeds leave unsized; tests go without, as their feeds name photos on hosts they must not
    /// reach.
    pub measurer: Option<fetch::measure::Measurer>,
}

impl FromRef<AppState> for Arc<Auth> {
    fn from_ref(state: &AppState) -> Self {
        state.auth.clone()
    }
}

pub async fn init(config: Config) -> Result<AppState, Box<dyn Error + Send + Sync>> {
    // Statements log at DEBUG, slow ones at WARN; a connection is pinged only after sitting idle.
    let mut options = ConnectOptions::new(&config.database.url);
    options
        .sqlx_logging_level(LevelFilter::Debug)
        .sqlx_slow_statements_logging_settings(LevelFilter::Warn, Duration::from_millis(500))
        .test_before_acquire_if_idle_for(Duration::from_secs(30));
    let db = Database::connect(options).await?;
    Migrator::up(&db, None).await?;
    let auth = Arc::new(auth::build(&config, db.clone()).await?);
    let push = config
        .push
        .as_ref()
        .map(push::Fcm::load)
        .transpose()?
        .map(Arc::new);
    let search = Arc::new(search::Search::open(&config.search.dir, &db).await?);
    let http = fetch::http_client();
    let measurer = fetch::measure::Measurer::new(config.image_proxy.as_ref(), http.clone());
    Ok(AppState {
        db,
        auth,
        config: Arc::new(config),
        http,
        rsshub: Arc::default(),
        push,
        search,
        measurer: Some(measurer),
    })
}

/// Logs at INFO unless `RUST_LOG` says otherwise.
pub fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
}

/// Resolves once the server is told to stop: by ctrl-c, or by SIGTERM, which Docker and systemd stop it with.
/// Requests under way are then answered before it exits.
pub async fn stopped() {
    let interrupted = async {
        tokio::signal::ctrl_c()
            .await
            .expect("ctrl-c can be listened for");
    };
    #[cfg(unix)]
    let terminated = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM can be listened for")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminated = std::future::pending::<()>();
    tokio::select! {
        () = interrupted => {}
        () = terminated => {}
    }
    tracing::info!("stopping");
}

pub fn router(state: AppState) -> Router {
    let mut app = Router::new().nest("/api", api::router(state.auth.clone()));
    if state.config.mcp.enabled {
        app = app.merge(api::mcp_router(&state));
    }
    if let Some(dir) = &state.config.server.web_dir {
        app = app.fallback_service(web::service(dir));
    }
    // Leaves out images, event streams and tiny bodies by default; the translation stream is added after the layer.
    app.layer(CompressionLayer::new())
        .merge(api::translation_router())
        .with_state(state)
}
