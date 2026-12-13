//! Optional translation of the transcription protocol to providers. No access to YANRR's database.
use std::{
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::{fs, sync::Semaphore};

use crate::{
    fetch,
    transcription::protocol::{self, Failure, Job, Status, Submission, Utterance, Word},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    AssemblyAi,
    Deepgram,
}

#[derive(Clone, Deserialize)]
pub struct Config {
    pub listen: SocketAddr,
    pub dir: PathBuf,
    pub key: String,
    pub provider: Provider,
    pub assemblyai_key: Option<String>,
    pub deepgram_key: Option<String>,
    #[serde(default = "assemblyai_url")]
    pub assemblyai_url: String,
    #[serde(default = "deepgram_url")]
    pub deepgram_url: String,
    pub model: Option<String>,
}

fn assemblyai_url() -> String {
    "https://api.assemblyai.com".into()
}
fn deepgram_url() -> String {
    "https://api.deepgram.com".into()
}

struct Gateway {
    config: Config,
    http: reqwest::Client,
    session: u128,
    slots: Arc<Semaphore>,
}

/// Keep the mapping across configuration changes. Never persist the input URL or either API key.
#[derive(Serialize, Deserialize)]
enum Stored {
    Assembly {
        remote_id: String,
        origin: String,
        terminal: Option<Status>,
    },
    Running(String),
    Finished(Status),
}

const MAX_RUNNING: u32 = 4;
const RETENTION: Duration = Duration::from_secs(48 * 3600);

/// On a normal shutdown let synchronous requests finish writing their results.
#[derive(Clone)]
pub struct Drain(Arc<Semaphore>);
impl Drain {
    pub async fn wait(self) {
        let _permits = self.0.acquire_many(MAX_RUNNING).await;
    }
}

pub async fn router(config: Config) -> io::Result<(Router, Drain)> {
    let upstream = match config.provider {
        Provider::AssemblyAi => &config.assemblyai_key,
        Provider::Deepgram => &config.deepgram_key,
    };
    if config.key.trim().len() < 32 || upstream.as_deref().is_none_or(|key| key.trim().is_empty()) {
        return Err(io::Error::other(
            "set a gateway key of at least 32 characters and the selected provider's key",
        ));
    }
    fs::create_dir_all(&config.dir).await?;
    let dir = config.dir.clone();
    tokio::spawn(async move {
        loop {
            if let Err(err) = cleanup(&dir).await {
                tracing::warn!("cleaning up transcripts: {err}");
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
    let slots = Arc::new(Semaphore::new(MAX_RUNNING as usize));
    let gateway = Arc::new(Gateway {
        config,
        http: fetch::http_client(),
        session: rand::random(),
        slots: slots.clone(),
    });
    let app = Router::new()
        .route("/v2/transcript", post(submit))
        .route("/v2/transcript/{id}", get(poll))
        .with_state(gateway);
    Ok((app, Drain(slots)))
}

fn local_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

async fn cleanup(dir: &std::path::Path) -> io::Result<()> {
    let mut entries = fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("json" | "tmp")
        ) && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(local_id)
            && entry
                .metadata()
                .await?
                .modified()?
                .elapsed()
                .is_ok_and(|age| age > RETENTION)
        {
            fs::remove_file(path).await?;
        }
    }
    Ok(())
}

impl Gateway {
    fn authorize(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        if headers
            .get(header::AUTHORIZATION)
            .is_some_and(|key| key.as_bytes() == self.config.key.as_bytes())
        {
            Ok(())
        } else {
            Err(StatusCode::UNAUTHORIZED)
        }
    }

    async fn store(&self, id: &str, record: Stored) -> io::Result<()> {
        let path = self.config.dir.join(format!("{id}.json"));
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&record)?).await?;
        fs::rename(tmp, path).await
    }
}

type Answer = Result<Response, StatusCode>;

fn busy(delay: Duration) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, delay.as_secs().to_string())],
    )
        .into_response()
}

async fn submit(
    State(gateway): State<Arc<Gateway>>,
    headers: HeaderMap,
    Json(body): Json<Submission>,
) -> Answer {
    gateway.authorize(&headers)?;
    if !protocol::public_audio(&body.audio_url) || !body.speaker_labels || !body.language_detection
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let id = format!("{:032x}", rand::random::<u128>());
    let config = &gateway.config;
    match config.provider {
        Provider::AssemblyAi => {
            let base = config.assemblyai_url.trim_end_matches('/');
            let mut input = json!(body);
            if let Some(model) = &config.model {
                input["speech_models"] = json!([model]);
            }
            let request = gateway
                .http
                .post(format!("{base}/v2/transcript"))
                .json(&input);
            let job = match protocol::send(request, config.assemblyai_key.as_deref()).await {
                Ok(job) => job,
                Err(Failure::RetryAfter(delay)) => return Ok(busy(delay)),
                Err(Failure::Missing | Failure::Rejected) => {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
                Err(Failure::Uncertain) => return Err(StatusCode::BAD_GATEWAY),
            };
            let record = Stored::Assembly {
                remote_id: job.id,
                origin: base.into(),
                terminal: match job.state {
                    Status::Processing | Status::Queued => None,
                    state => Some(state),
                },
            };
            gateway
                .store(&id, record)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        Provider::Deepgram => {
            let Ok(slot) = gateway.slots.clone().try_acquire_owned() else {
                return Ok(busy(Duration::from_secs(30)));
            };
            gateway
                .store(&id, Stored::Running(gateway.session.to_string()))
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let local = id.clone();
            tokio::spawn(async move {
                let _slot = slot;
                let result = deepgram(&gateway, &body.audio_url).await;
                if let Err(err) = gateway.store(&local, Stored::Finished(result)).await {
                    tracing::error!("saving transcript: {err}");
                }
            });
        }
    }
    Ok(Json(Job {
        id,
        state: Status::Queued,
    })
    .into_response())
}

async fn poll(
    State(gateway): State<Arc<Gateway>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Answer {
    gateway.authorize(&headers)?;
    if !local_id(&id) {
        return Err(StatusCode::NOT_FOUND);
    }
    let path = gateway.config.dir.join(format!("{id}.json"));
    let bytes = fs::read(path).await.map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;
    let stored: Stored =
        serde_json::from_slice(&bytes).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let state = match stored {
        Stored::Finished(state)
        | Stored::Assembly {
            terminal: Some(state),
            ..
        } => state,
        Stored::Running(session) if session == gateway.session.to_string() => Status::Processing,
        Stored::Running(_) => Status::Error { uncertain: true },
        Stored::Assembly {
            remote_id,
            origin,
            terminal: None,
        } => {
            // Do not follow a URL from disk with a credential meant for a different host.
            if origin != gateway.config.assemblyai_url.trim_end_matches('/')
                || !protocol::valid_id(&remote_id)
            {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            let key = gateway
                .config
                .assemblyai_key
                .as_deref()
                .filter(|key| !key.is_empty())
                .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
            let request = gateway
                .http
                .get(format!("{origin}/v2/transcript/{remote_id}"));
            let job = match protocol::send(request, Some(key)).await {
                Ok(job) => job,
                Err(Failure::RetryAfter(delay)) => return Ok(busy(delay)),
                Err(Failure::Missing) => return Err(StatusCode::NOT_FOUND),
                Err(_) => return Err(StatusCode::BAD_GATEWAY),
            };
            if job.id != remote_id {
                return Err(StatusCode::BAD_GATEWAY);
            }
            job.state
        }
    };
    Ok(Json(Job { id, state }).into_response())
}

#[derive(Deserialize)]
struct DeepgramResponse {
    metadata: Metadata,
    results: Results,
}
#[derive(Deserialize)]
struct Metadata {
    duration: f64,
}
#[derive(Deserialize)]
struct Results {
    utterances: Vec<Turn>,
}
#[derive(Deserialize)]
struct Turn {
    speaker: u32,
    start: f64,
    end: f64,
    transcript: String,
    words: Option<Vec<DeepgramWord>>,
}

#[derive(Deserialize)]
struct DeepgramWord {
    word: String,
    punctuated_word: Option<String>,
    start: f64,
    end: f64,
}

async fn deepgram(gateway: &Gateway, url: &str) -> Status {
    let config = &gateway.config;
    let key = config
        .deepgram_key
        .as_deref()
        .expect("validated at startup");
    // The reader already has a job ID. Retry only unaccepted work under that ID, within
    // the original one-hour request budget so shutdown can still drain all running jobs.
    let deadline = Instant::now() + Duration::from_secs(3600);
    let response = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Status::Error { uncertain: false };
        }
        let request = gateway
            .http
            .post(format!(
                "{}/v1/listen",
                config.deepgram_url.trim_end_matches('/')
            ))
            .query(&[
                ("model", config.model.as_deref().unwrap_or("nova-3")),
                ("language", "multi"),
                ("diarize_model", "latest"),
                ("punctuate", "true"),
                ("utterances", "true"),
            ])
            .header(header::AUTHORIZATION, format!("Token {key}"))
            .json(&json!({"url":url}))
            .timeout(remaining);
        match protocol::execute(request).await {
            Ok(response) => break response,
            Err(Failure::RetryAfter(delay)) if Instant::now() + delay < deadline => {
                tokio::time::sleep(delay).await;
            }
            Err(Failure::Uncertain) => return Status::Error { uncertain: true },
            Err(_) => return Status::Error { uncertain: false },
        }
    };
    let Ok(data) = response.json::<DeepgramResponse>().await else {
        return Status::Error { uncertain: true };
    };
    Status::Completed {
        audio_duration: data.metadata.duration,
        language_code: None,
        utterances: data
            .results
            .utterances
            .into_iter()
            .map(|u| Utterance {
                speaker: u.speaker.to_string(),
                start: (u.start * 1000.0).round() as u64,
                end: (u.end * 1000.0).round() as u64,
                text: u.transcript,
                words: u.words.map(|words| {
                    words
                        .into_iter()
                        .map(|w| Word {
                            text: w.punctuated_word.unwrap_or(w.word),
                            start: (w.start * 1000.0).round() as u64,
                            end: (w.end * 1000.0).round() as u64,
                        })
                        .collect()
                }),
            })
            .collect(),
    }
}
