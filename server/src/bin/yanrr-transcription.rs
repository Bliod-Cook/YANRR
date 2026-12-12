//! Standalone transcription adapter. Only this binary reads [transcription_gateway].
use std::error::Error;

use serde::Deserialize;
use yanrr::{
    config,
    transcription_gateway::{self, Config},
};

#[derive(Deserialize)]
struct Settings {
    transcription_gateway: Config,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    yanrr::init_logging();
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".into());
    let settings: Settings = config::load(&path)?;
    let listener = tokio::net::TcpListener::bind(settings.transcription_gateway.listen).await?;
    let (app, drain) = transcription_gateway::router(settings.transcription_gateway).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(yanrr::stopped())
        .await?;
    drain.wait().await;
    Ok(())
}
