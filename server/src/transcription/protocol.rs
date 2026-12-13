//! The wire format shared by the optional adapter and the server. See docs/transcription.openapi.yaml.
use std::time::Duration;

use reqwest::{RequestBuilder, Response, StatusCode, Url, header};
use serde::{Deserialize, Serialize};

use crate::fetch::http::retry_after;

#[derive(Deserialize, Serialize)]
pub struct Submission {
    pub audio_url: String,
    pub speaker_labels: bool,
    pub language_detection: bool,
}

pub fn public_audio(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && crate::image::target::allows(&url)
            && url.host_str().is_some_and(|h| {
                !h.trim_end_matches('.').ends_with(".localhost")
                    && h.trim_end_matches('.') != "localhost"
            })
    })
}

#[derive(Deserialize, Serialize)]
pub struct Job {
    pub id: String,
    #[serde(flatten)]
    pub state: Status,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Status {
    Queued,
    Processing,
    Completed {
        audio_duration: f64,
        language_code: Option<String>,
        utterances: Vec<Utterance>,
    },
    Error {
        #[serde(default)]
        uncertain: bool,
    },
}

#[derive(Deserialize, Serialize)]
pub struct Utterance {
    pub speaker: String,
    pub start: u64,
    pub end: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Word>>,
}

#[derive(Deserialize, Serialize)]
pub struct Word {
    pub text: String,
    pub start: u64,
    pub end: u64,
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub enum Failure {
    /// No connection was made, or the service explicitly declined to accept work.
    RetryAfter(Duration),
    Missing,
    Rejected,
    Uncertain,
}

/// Never log the response body: even errors may contain a private enclosure URL.
pub async fn send(request: RequestBuilder, key: Option<&str>) -> Result<Job, Failure> {
    let request = match key.filter(|k| !k.is_empty()) {
        Some(key) => request.header(header::AUTHORIZATION, key),
        None => request,
    };
    let response = execute(request).await?;
    let job: Job = response.json().await.map_err(|_| Failure::Uncertain)?;
    if !valid_id(&job.id) {
        return Err(Failure::Uncertain);
    }
    Ok(job)
}

/// Use the same acceptance rules for requests from the reader and from the adapter.
pub(crate) async fn execute(request: RequestBuilder) -> Result<Response, Failure> {
    const BACKOFF: Duration = Duration::from_secs(30);
    let response = request.send().await.map_err(|error| {
        if error.is_connect() {
            Failure::RetryAfter(BACKOFF)
        } else {
            Failure::Uncertain
        }
    })?;
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        let delay = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(retry_after)
            .unwrap_or(BACKOFF)
            .clamp(Duration::from_secs(1), Duration::from_secs(24 * 3600));
        // HTTP dates need rounding up before forwarding the delay as whole seconds.
        let seconds = delay.as_secs() + u64::from(delay.subsec_nanos() != 0);
        return Err(Failure::RetryAfter(Duration::from_secs(seconds)));
    }
    if matches!(response.status().as_u16(), 404 | 410) {
        return Err(Failure::Missing);
    }
    if response.status().is_client_error() && response.status().as_u16() != 408 {
        return Err(Failure::Rejected);
    }
    if !response.status().is_success() {
        return Err(Failure::Uncertain);
    }
    Ok(response)
}
