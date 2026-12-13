mod common;

use std::time::Duration;

use common::{Fixtures, Reply, TestApp, assert_error, json, json_feed, subscribe};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{Value, json};
use yanrr::transcription_gateway::{self, Config, Provider};

const API: &str = "/api/entries/transcription";
const SUBMIT: &str = "/v2/transcript";
const POLL: &str = "/v2/transcript/job-1";
const AUDIO: &str = "https://example.com/show.mp3?token=private";

async fn episode(app: &TestApp, fixtures: &Fixtures, audio: &str, view: i16) -> String {
    let feed = json_feed(json!([{"id":"podcast", "title":"Interview", "attachments":[
        {"url":"https://example.com/show.srt", "mime_type":"text/srt"},
        {"url":audio,"mime_type":"audio/mpeg"}
    ]}]));
    fixtures.set("/show", Reply::Body(feed));
    app.sign_up("listener@example.com").await;
    subscribe(app, &fixtures.url("/show"), json!({"view":view})).await;
    json(app.post("/api/entries", json!({})).await).await["data"][0]["entries"]["id"]
        .as_str()
        .unwrap()
        .into()
}

async fn server(url: String, key: String) -> TestApp {
    TestApp::spawn_with(|config| {
        config.transcription = Some(yanrr::config::TranscriptionConfig {
            base_url: url,
            api_key: Some(key),
            identify_speakers: true,
        })
    })
    .await
}

/// The only job in a single-episode test, including the delay before it may run again.
async fn job(app: &TestApp) -> (String, Option<String>, Option<i64>) {
    let sql = "SELECT status, remote_id, extract(epoch FROM due_at - now())::bigint AS delay
               FROM transcriptions";
    let row = app
        .state
        .db
        .query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap();
    (
        row.try_get("", "status").unwrap(),
        row.try_get("", "remote_id").unwrap(),
        row.try_get("", "delay").unwrap(),
    )
}

async fn make_due(app: &TestApp) {
    app.state
        .db
        .execute_unprepared("UPDATE transcriptions SET due_at=now()")
        .await
        .unwrap();
}

#[tokio::test]
async fn unsupported_audio_is_distinct_from_an_episode_without_a_job() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let id = episode(&app, &fixtures, "http://127.0.0.1/private.mp3", 4).await;
    assert_eq!(
        json(app.get(&format!("{API}?entryId={id}")).await).await,
        json!({"code":0,"data":{"status":"unsupported"}})
    );
    assert_error(app.post(API, json!({"entryId":id})).await, 404, 3000).await;
    assert!(!yanrr::transcription::run_next(&app.state).await.unwrap());
}

#[tokio::test]
async fn rate_limiting_through_the_gateway_defers_submissions_and_polls_separately() {
    let fixtures = Fixtures::spawn().await;
    let dir = tempfile::tempdir().unwrap();
    let mut config = gateway_config(&dir);
    config.assemblyai_url = fixtures.url("");
    config.assemblyai_key = Some("secret".into());
    let app = server(gateway(config).await, GATEWAY_KEY.into()).await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    let run = || yanrr::transcription::run_next(&app.state);
    fixtures.set(SUBMIT, Reply::Headers(429, &[("retry-after", "120")]));
    app.post(API, json!({"entryId":id})).await;
    assert!(run().await.unwrap());
    let (status, remote_id, delay) = job(&app).await;
    assert_eq!(status, "queued");
    assert_eq!(remote_id, None);
    assert!(delay.unwrap() >= 110);
    assert!(!run().await.unwrap());

    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"job-1","status":"queued"}).to_string()),
    );
    make_due(&app).await;
    assert!(run().await.unwrap());
    let (_, accepted, _) = job(&app).await;
    assert!(accepted.is_some());
    fixtures.set(POLL, Reply::Headers(429, &[("retry-after", "120")]));
    make_due(&app).await;
    assert!(run().await.unwrap());
    let (status, remote_id, delay) = job(&app).await;
    assert_eq!(status, "processing");
    assert_eq!(remote_id, accepted);
    assert!(delay.unwrap() >= 110);
    fixtures.set(
        POLL,
        Reply::Body(
            json!({"id":"job-1","status":"completed","audio_duration":2,"utterances":[]})
                .to_string(),
        ),
    );
    make_due(&app).await;
    assert!(run().await.unwrap());
    assert_eq!(job(&app).await.0, "completed");
    assert_eq!(fixtures.requests(SUBMIT).len(), 2);
    assert_eq!(fixtures.requests(POLL).len(), 2);
}

#[tokio::test]
async fn connection_refusal_is_retryable_but_a_lost_response_is_not() {
    let fixtures = Fixtures::spawn().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app = server(
        format!("http://{}", listener.local_addr().unwrap()),
        "secret".into(),
    )
    .await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    app.post(API, json!({"entryId":id})).await;
    drop(listener);
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    let (status, _, delay) = job(&app).await;
    assert_eq!(status, "queued");
    assert!(delay.unwrap() > 0);

    let mut restored = app.state.clone();
    std::sync::Arc::make_mut(&mut restored.config)
        .transcription
        .as_mut()
        .unwrap()
        .base_url = fixtures.url("");
    fixtures.set(SUBMIT, Reply::Status(503));
    make_due(&app).await;
    assert!(yanrr::transcription::run_next(&restored).await.unwrap());
    assert_eq!(job(&app).await, ("uncertain".into(), None, None));
    assert!(!yanrr::transcription::run_next(&restored).await.unwrap());
    assert_eq!(fixtures.requests(SUBMIT).len(), 1);
}

#[tokio::test]
async fn unaccepted_submissions_expire_without_billing_and_explicit_retry_keeps_the_new_id() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    app.post(API, json!({"entryId":id})).await;
    fixtures.set(SUBMIT, Reply::Status(429));
    let run = || yanrr::transcription::run_next(&app.state);
    assert!(run().await.unwrap());
    assert_eq!(job(&app).await.0, "queued");
    app.state
        .db
        .execute_unprepared(
            "UPDATE transcriptions SET started_at=now()-interval '25 hours', due_at=now()",
        )
        .await
        .unwrap();
    assert!(run().await.unwrap());
    assert_eq!(job(&app).await, ("failed".into(), None, None));
    assert_eq!(fixtures.requests(SUBMIT).len(), 1);

    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"job-2","status":"error"}).to_string()),
    );
    app.post(API, json!({"entryId":id,"retry":true})).await;
    assert!(run().await.unwrap());
    assert_eq!(
        job(&app).await,
        ("failed".into(), Some("job-2".into()), None)
    );
}

#[tokio::test]
async fn paid_requests_need_an_audio_subscription_and_never_take_a_client_url() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    assert_error(app.get(&format!("{API}?entryId=1")).await, 401, 1000).await;
    let id = episode(&app, &fixtures, AUDIO, 0).await;
    assert_error(app.post(API, json!({"entryId":id})).await, 404, 3000).await;
    assert_error(app.get(&format!("{API}?entryId={id}")).await, 404, 3000).await;
    assert_error(
        app.post(API, json!({"entryId":id, "url":AUDIO})).await,
        400,
        4,
    )
    .await;
    app.state
        .db
        .execute_unprepared("UPDATE subscriptions SET view=4; UPDATE entries SET attachments=NULL")
        .await
        .unwrap();
    assert_error(app.post(API, json!({"entryId":id})).await, 404, 3000).await;
    assert!(fixtures.requests(SUBMIT).is_empty());
}

#[tokio::test]
async fn rules_queue_only_matching_new_audio_on_the_server() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let item = |title: &str, url: &str| {
        json!({
            "id":title, "title":title,"attachments":[{"url":url,"mime_type":"audio/mpeg"}]
        })
    };
    let old = item("Show old", "https://example.com/old.mp3");
    fixtures.set("/live", Reply::Body(json_feed(json!([old]))));
    let rules = json!([
        {"name":"Podcast", "condition":[[{"field":"entry_title","operator":"contains","value":"Show"}]], "result":{"transcription":true}},
        {"name":"Hide", "condition":[[{"field":"entry_title","operator":"eq","value":"Show blocked"}]], "result":{"block":true}},
        {"name":"Disabled", "condition":[], "result":{"disabled":true,"transcription":true}}
    ]);
    // The same episode matches two subscribers. Only one job should reach the provider.
    let url = fixtures.url("/live");
    app.sign_up("first@example.com").await;
    let feed_id = subscribe(&app, &url, json!({"view":4}))
        .await
        .parse()
        .unwrap();
    app.put("/api/actions", json!({"rules":rules})).await;
    app.sign_up("second@example.com").await;
    subscribe(&app, &url, json!({"view":4})).await;
    app.put("/api/actions", json!({"rules":rules})).await;
    assert_eq!(
        json(app.get("/api/actions").await).await["data"]["rules"],
        rules
    );
    let incoming = json!([
        old, item("Show new", AUDIO), item("News", "https://example.com/news.mp3"),
        item("Show blocked", "https://example.com/blocked.mp3"), item("Show local", "http://localhost/private.mp3"),
        {"id":"missing", "title":"Show notes", "content_text":"No audio"}
    ]);
    fixtures.set("/live", Reply::Body(json_feed(incoming)));
    let completed = json!({
        "id":"job-1", "status":"completed", "audio_duration":2,
        "utterances":[{"speaker":"A","start":100,"end":900,"text":"Hello."}]
    });
    fixtures.set(SUBMIT, Reply::Body(completed.to_string()));
    yanrr::fetch::refresh_feed(&app.state, feed_id)
        .await
        .unwrap();
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    yanrr::fetch::refresh_feed(&app.state, feed_id)
        .await
        .unwrap();
    let timeline = json(app.post("/api/entries", json!({})).await).await;
    let new = timeline["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["entries"]["title"] == "Show new")
        .unwrap();
    let result = json(app.post(API, json!({"entryId":new["entries"]["id"]})).await).await;
    assert_eq!(result["data"]["status"], "completed");

    let mut disabled = app.state.clone();
    std::sync::Arc::make_mut(&mut disabled.config).transcription = None;
    fixtures.set(
        "/live",
        Reply::Body(json_feed(json!([item("Show unconfigured", AUDIO)]))),
    );
    yanrr::fetch::refresh_feed(&disabled, feed_id)
        .await
        .unwrap();
    app.state
        .db
        .execute_unprepared("UPDATE subscriptions SET view=0")
        .await
        .unwrap();
    fixtures.set(
        "/live",
        Reply::Body(json_feed(json!([item("Show non-audio view", AUDIO)]))),
    );
    yanrr::fetch::refresh_feed(&app.state, feed_id)
        .await
        .unwrap();
    assert!(!yanrr::transcription::run_next(&app.state).await.unwrap());
    let posts = fixtures.requests(SUBMIT);
    assert_eq!(posts.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&posts[0].body).unwrap()["audio_url"],
        AUDIO
    );
}

#[tokio::test]
async fn names_speakers_after_publishing_the_transcript_without_resubmitting_audio() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let mut worker = app.state.clone();
    let mut ai = common::fake_ai(&fixtures);
    ai.base_url = fixtures.url("/speaker-ai");
    std::sync::Arc::make_mut(&mut worker.config).ai = Some(ai);
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    let path = format!("{API}?entryId={id}");
    app.state
        .db
        .execute_unprepared(
            "UPDATE entries SET content='<p>【主播】Yiwen</p><p>【嘉宾】徐熠兴</p>'",
        )
        .await
        .unwrap();
    let reply = json!({
        "id":"job", "status":"completed", "language_code":"zh", "audio_duration":5,
        "utterances":[
            {"speaker":"A","start":0,"end":1200,"text":"我是艺文。"},
            {"speaker":"B","start":1420,"end":4500,"text":"我是徐一星。"}
        ]
    });
    fixtures.set(SUBMIT, Reply::Body(reply.to_string()));
    let chat = "/speaker-ai/chat/completions";
    let labels = json!({"speakers":[
        {"id":"A","role":"host","name":"Yiwen","turns":[1]},
        {"id":"B","role":"guest","name":"徐熠兴","turns":[2]},
        {"id":"X","role":"host","name":"Yiwen","turns":[1]}
    ]});
    fixtures.set(
        chat,
        Reply::Body(
            json!({"choices":[{"message":{"content":format!("```json\n{labels}\n```")}}]})
                .to_string(),
        ),
    );
    let run = || yanrr::transcription::run_next(&worker);
    for success in [true, false] {
        if !success {
            fixtures.set(chat, Reply::Status(500));
            app.state
                .db
                .execute_unprepared(
                    "UPDATE entries SET attachments=replace(attachments::text, 'show.mp3', 'new.mp3')::jsonb",
                )
                .await
                .unwrap();
        }
        let body = json!({"entryId":id});
        assert_eq!(
            json(app.post(API, body.clone()).await).await["data"]["status"],
            "processing"
        );
        assert!(run().await.unwrap());
        let pending = json(app.get(&path).await).await["data"].clone();
        assert_eq!(pending["status"], "completed");
        assert_eq!(pending["segments"][1]["speaker"], "B");
        assert_eq!(pending["speakersPending"], true);
        let (a, b) = tokio::join!(run(), run());
        assert_ne!(a.unwrap(), b.unwrap());
        let result = json(app.post(API, body).await).await["data"].clone();
        assert_eq!(result["segments"], pending["segments"]);
        assert!(result.get("speakersPending").is_none());
        if success {
            assert_eq!(
                result["speakers"],
                json!({"A":{"name":"Yiwen","role":"host"},"B":{"name":"徐熠兴","role":"guest"}})
            );
        } else {
            assert!(result.get("speakers").is_none());
        }
        assert!(!run().await.unwrap());
    }
    assert_eq!(fixtures.requests(SUBMIT).len(), 2);
    let requests = fixtures.requests(chat);
    assert_eq!(requests.len(), 2);
    let request = &requests[0];
    assert_eq!(request.authorization.as_deref(), Some("Bearer ai-key"));
    assert!(request.body.contains("徐熠兴") && request.body.contains("我是徐一星"));
    assert!(!request.body.contains("token=private") && !request.body.contains("<p>"));
}

#[tokio::test]
async fn submits_once_resumes_polling_and_caches_speaker_turns_by_source() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url("/"), "secret".into()).await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    let path = format!("{API}?entryId={id}");
    assert_eq!(
        json(app.get("/api/status/configs").await).await["data"]["transcription"],
        true
    );
    assert_eq!(
        json(app.get(&path).await).await,
        json!({"code":0,"data":null})
    );
    assert!(fixtures.requests(SUBMIT).is_empty());
    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"job-1", "status":"queued","utterances":null}).to_string()),
    );
    let body = json!({"entryId": id});
    let (a, b) = tokio::join!(app.post(API, body.clone()), app.post(API, body.clone()));
    for res in [a, b] {
        assert_eq!(json(res).await["data"]["status"], "processing");
    }
    let run = || yanrr::transcription::run_next(&app.state);
    let (a, b) = tokio::join!(run(), run());
    assert_ne!(a.unwrap(), b.unwrap());
    let posts = fixtures.requests(SUBMIT);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].authorization.as_deref(), Some("secret"));
    assert_eq!(
        serde_json::from_str::<Value>(&posts[0].body).unwrap(),
        json!({"audio_url":AUDIO, "speaker_labels":true,"language_detection":true})
    );
    // Only the database survives between worker iterations.
    let completed = json!({
        "id": "job-1", "status": "completed", "language_code": "en", "audio_duration": 3.25, "audio_url": AUDIO,
        "utterances": [
            {"speaker": "A", "start": 100, "end": 900, "text": "Hello.", "words": []},
            {"speaker": "B", "start": 910, "end": 3020, "text": "Hi! 你好。", "words": [
                {"text":"Hi!", "start":931, "end":1430},
                {"text":"你", "start":1575, "end":1900},
                {"text":"好。", "start":1920, "end":3001}
            ]},
            {"speaker": "A", "start": 3050, "end": 3250, "text": "Hey!"}
        ]
    });
    for reply in [
        Reply::Status(503),
        Reply::Body(json!({"id":"job-1", "status":"processing"}).to_string()),
        Reply::Body(completed.to_string()),
    ] {
        fixtures.set(POLL, reply);
        assert_eq!(
            json(app.get(&path).await).await["data"]["status"],
            "processing"
        );
        make_due(&app).await;
        assert!(run().await.unwrap());
    }
    let result = json(app.get(&path).await).await;
    assert_eq!(
        result["data"],
        json!({"status":"completed", "durationMs":3250,"language":"en", "segments":[
        {"speaker":"A","startMs":100,"endMs":900,"text":"Hello."},
        {"speaker":"B","startMs":931,"endMs":1430,"text":"Hi!"},
        {"speaker":"B","startMs":1575,"endMs":3001,"text":"你好。"},
        {"speaker":"A","startMs":3050,"endMs":3250,"text":"Hey!"}]})
    );
    assert_eq!(json(app.post(API, body).await).await, result);
    assert!(!run().await.unwrap());
    assert_eq!(fixtures.requests(SUBMIT).len(), 1);
    assert_eq!(
        fixtures.requests(POLL)[0].authorization.as_deref(),
        Some("secret")
    );
    app.state
        .db
        .execute_unprepared("UPDATE subscriptions SET view=0")
        .await
        .unwrap();
    assert_error(app.get(&path).await, 404, 3000).await;
    app.state.db.execute_unprepared(
        "UPDATE subscriptions SET view=4;
         UPDATE entries SET attachments=jsonb_set(attachments,'{1,url}','\"https://example.com/new.mp3\"')").await.unwrap();
    assert_eq!(
        json(app.get(&path).await).await,
        json!({"code":0,"data":null})
    );
}

#[tokio::test]
async fn interrupted_submission_is_never_replayed_without_an_explicit_retry() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    let body = json!({"entryId": id});
    app.post(API, body.clone()).await;
    app.state
        .db
        .execute_unprepared("UPDATE transcriptions SET status='submitting', due_at=now()")
        .await
        .unwrap();
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    assert_eq!(
        json(app.post(API, body).await).await["data"]["status"],
        "uncertain"
    );
    assert!(fixtures.requests(SUBMIT).is_empty());
    fixtures.set(SUBMIT, Reply::Failed(400, "secret details"));
    app.post(API, json!({"entryId":id,"retry":true})).await;
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    assert_eq!(
        json(app.get(&format!("{API}?entryId={id}")).await).await["data"],
        json!({"status":"failed"})
    );
}

#[tokio::test]
async fn missing_remote_job_stops_polling_without_resubmitting() {
    let fixtures = Fixtures::spawn().await;
    let app = server(fixtures.url(""), "secret".into()).await;
    let id = episode(&app, &fixtures, AUDIO, 4).await;
    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"job-1","status":"queued"}).to_string()),
    );
    fixtures.set(POLL, Reply::Status(404));
    let body = json!({"entryId":id});
    app.post(API, body.clone()).await;
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    make_due(&app).await;
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    assert_eq!(
        json(app.post(API, body).await).await["data"]["status"],
        "uncertain"
    );
    assert_eq!(fixtures.requests(SUBMIT).len(), 1);
    assert_eq!(
        job(&app).await,
        ("uncertain".into(), Some("job-1".into()), None)
    );
    app.post(API, json!({"entryId":id,"retry":true})).await;
    assert_eq!(job(&app).await.1, None);
}

const GATEWAY_KEY: &str = "test-only-secret-for-the-gateway-1234";

fn gateway_config(dir: &tempfile::TempDir) -> Config {
    serde_json::from_value(json!({
        "listen": "127.0.0.1:0", "dir": dir.path(), "provider": "assemblyai", "key": GATEWAY_KEY,
    }))
    .unwrap()
}

async fn gateway(config: Config) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (app, _) = transcription_gateway::router(config).await.unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn full_deepgram_gateway_declines_new_work_before_acceptance() {
    let fixtures = Fixtures::spawn().await;
    fixtures.set("/v1/listen", Reply::Hang);
    let dir = tempfile::tempdir().unwrap();
    let mut config = gateway_config(&dir);
    config.provider = Provider::Deepgram;
    config.deepgram_key = Some("secret".into());
    config.deepgram_url = fixtures.url("");
    let url = gateway(config).await;
    let client = reqwest::Client::new();
    let submit = || {
        client
            .post(format!("{url}{SUBMIT}"))
            .header("Authorization", GATEWAY_KEY)
            .json(&json!({"audio_url":AUDIO,"speaker_labels":true,"language_detection":true}))
            .send()
    };
    for _ in 0..4 {
        assert_eq!(submit().await.unwrap().status(), 200);
    }
    let fifth = submit().await.unwrap();
    assert_eq!(fifth.status(), 429);
    assert_eq!(fifth.headers()["retry-after"], "30");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
}

#[tokio::test]
async fn deepgram_retries_rejected_work_under_the_same_gateway_id() {
    let fixtures = Fixtures::spawn().await;
    let dir = tempfile::tempdir().unwrap();
    let mut config = gateway_config(&dir);
    config.provider = Provider::Deepgram;
    config.deepgram_key = Some("secret".into());
    config.deepgram_url = fixtures.url("");
    let url = gateway(config).await;
    let client = reqwest::Client::new();
    fixtures.set("/v1/listen", Reply::Headers(429, &[("retry-after", "1")]));
    let response = client
        .post(format!("{url}{SUBMIT}"))
        .header("Authorization", GATEWAY_KEY)
        .json(&json!({"audio_url":AUDIO,"speaker_labels":true,"language_detection":true}))
        .send()
        .await
        .unwrap();
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(Duration::from_secs(8), async {
        while fixtures.requests("/v1/listen").is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        fixtures.set(
            "/v1/listen",
            Reply::Body(json!({"metadata":{"duration":1},"results":{"utterances":[]}}).to_string()),
        );
        loop {
            let response = client
                .get(format!("{url}{SUBMIT}/{id}"))
                .header("Authorization", GATEWAY_KEY)
                .send()
                .await
                .unwrap();
            let result = json(response).await;
            assert_eq!(result["id"], id);
            if result["status"] != "processing" {
                assert_eq!(result["status"], "completed");
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fixtures.requests("/v1/listen").len(), 2);
}

#[tokio::test]
async fn gateway_authenticates_and_routes_old_jobs_after_a_switch() {
    let fixtures = Fixtures::spawn().await;
    fixtures.set(
        POLL,
        Reply::Body(
            json!({"id":"job-1","status":"completed","audio_duration":2,
        "utterances":[{"speaker":"A","start":0,"end":1500,"text":"Hello"}]})
            .to_string(),
        ),
    );
    let dir = tempfile::tempdir().unwrap();
    let mut config = gateway_config(&dir);
    config.assemblyai_url = fixtures.url("");
    config.deepgram_url = fixtures.url("");
    config.assemblyai_key = Some("first".into());
    config.deepgram_key = Some("second".into());
    let first = gateway(config.clone()).await;
    let body = json!({"audio_url":AUDIO,"speaker_labels":true,"language_detection":true});
    let client = reqwest::Client::new();
    let post = |url: &str| client.post(format!("{url}{SUBMIT}")).json(&body);
    assert_eq!(post(&first).send().await.unwrap().status(), 401);
    let submit = |url: &str| post(url).header("Authorization", GATEWAY_KEY);
    let invalid = json!({"audio_url":"http://127.0.0.1/internal", "speaker_labels":true, "language_detection":true});
    assert_eq!(
        submit(&first).json(&invalid).send().await.unwrap().status(),
        400
    );
    assert!(fixtures.requests(SUBMIT).is_empty());
    // Even when the POST returns a terminal error, keep the provider ID for reconciliation.
    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"failed-job","status":"error"}).to_string()),
    );
    let failed = json(submit(&first).send().await.unwrap()).await;
    let file = dir
        .path()
        .join(format!("{}.json", failed["id"].as_str().unwrap()));
    let stored = std::fs::read_to_string(file).unwrap();
    assert!(stored.contains("failed-job"));
    fixtures.set(
        SUBMIT,
        Reply::Body(json!({"id":"job-1","status":"queued"}).to_string()),
    );
    let first_job = json(submit(&first).send().await.unwrap()).await;
    let first_id = first_job["id"].as_str().unwrap();
    assert_ne!(first_id, "job-1");
    config.provider = Provider::Deepgram;
    let second = gateway(config.clone()).await;
    let get = |base: &str, id: &str| {
        client
            .get(format!("{base}{SUBMIT}/{id}"))
            .header("Authorization", GATEWAY_KEY)
    };
    let failed = json(
        get(&second, failed["id"].as_str().unwrap())
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(failed["status"], "error");
    assert_eq!(
        json(get(&second, first_id).send().await.unwrap()).await["status"],
        "completed"
    );
    assert_eq!(
        fixtures.requests(POLL)[0].authorization.as_deref(),
        Some("first")
    );
    fixtures.set(
        "/v1/listen",
        Reply::Body(
            json!({"metadata":{"duration":1.25},"results":{"utterances":[
            {"speaker":0,"start":0.21,"end":1.235,"transcript":"Hi! Bye.", "words":[
              {"word":"hi", "punctuated_word":"Hi!", "start":0.21, "end":0.62},
              {"word":"Bye.", "start":0.712, "end":1.235}
            ]}]}})
            .to_string(),
        ),
    );
    let second_job = json(submit(&second).send().await.unwrap()).await;
    let second_id = second_job["id"].as_str().unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let result = json(get(&second, second_id).send().await.unwrap()).await;
            if result["status"] == "completed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let restarted = gateway(config).await;
    let result = json(get(&restarted, second_id).send().await.unwrap()).await;
    assert_eq!(
        result["utterances"][0],
        json!({"speaker":"0","start":210,"end":1235,"text":"Hi! Bye.", "words":[
          {"text":"Hi!", "start":210, "end":620},
          {"text":"Bye.", "start":712, "end":1235}
        ]})
    );
    let requests = fixtures.requests("/v1/listen");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].authorization.as_deref(), Some("Token second"));
    assert_eq!(
        serde_json::from_str::<Value>(&requests[0].body).unwrap(),
        json!({"url":AUDIO})
    );
}

#[tokio::test]
#[ignore = "submits one public 30-second two-speaker sample for paid transcription"]
async fn live_interview() {
    let key = std::env::var("ASSEMBLYAI_API_KEY").expect("set ASSEMBLYAI_API_KEY");
    let dir = tempfile::tempdir().unwrap();
    let mut config = gateway_config(&dir);
    config.assemblyai_key = Some(key);
    let app = server(gateway(config).await, GATEWAY_KEY.into()).await;
    let fixtures = Fixtures::spawn().await;
    let sample = "https://raw.githubusercontent.com/pyannote/pyannote-audio/8edacbbfe59c081a444ea86af2c3bf70ba4a8e1d/tutorials/assets/sample.wav";
    let id = episode(&app, &fixtures, sample, 4).await;
    let response = json(app.post(API, json!({"entryId":id})).await).await;
    assert_eq!(response["data"]["status"], "processing");
    yanrr::transcription::spawn(app.state.clone());
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let response = json(app.get(&format!("{API}?entryId={id}")).await).await;
        let data = &response["data"];
        if data["status"] == "processing" {
            continue;
        }
        assert_eq!(data["status"], "completed");
        let turns = data["segments"].as_array().unwrap();
        let speakers: std::collections::HashSet<_> =
            turns.iter().filter_map(|t| t["speaker"].as_str()).collect();
        println!(
            "duration: {} ms; {} turns; speakers: {}",
            data["durationMs"],
            turns.len(),
            speakers.len()
        );
        assert!(speakers.len() >= 2);
        return;
    }
    panic!("still processing");
}

#[tokio::test]
async fn merging_a_duplicate_episode_reuses_its_transcription() {
    let f = Fixtures::spawn().await;
    let app = server(f.url(""), "secret".into()).await;
    let old_id = episode(&app, &f, AUDIO, 4).await;
    let source = json(app.post("/api/entries", json!({})).await).await;
    let feed_id = source["data"][0]["feeds"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let same = json!({"id":"podcast", "title":"Interview", "attachments":[{"url":AUDIO,"mime_type":"audio/mpeg"}]});
    f.set("/target", Reply::Body(json_feed(json!([same]))));
    yanrr::fetch::add_feed(&app.state, &f.url("/target"))
        .await
        .unwrap();
    f.set(SUBMIT, Reply::Body(json!({"id":"job-1","status":"completed","audio_duration":1,"utterances":[{"speaker":"A","start":0,"end":1000,"text":"one"}]}).to_string()));
    assert!(
        app.post(API, json!({"entryId":old_id}))
            .await
            .status()
            .is_success()
    );
    let mut worker = app.state.clone();
    std::sync::Arc::make_mut(&mut worker.config).ai = Some(common::fake_ai(&f));
    assert!(yanrr::transcription::run_next(&worker).await.unwrap());
    assert_eq!(job(&app).await.0, "speakers_queued");
    // The target also queued the same episode while the source was transcribing it.
    app.state
        .db
        .execute_unprepared(
            "INSERT INTO transcriptions (entry_id, source_hash, endpoint_hash, status)
             SELECT e.id, t.source_hash, t.endpoint_hash, 'queued'
             FROM entries e JOIN transcriptions t ON e.id <> t.entry_id",
        )
        .await
        .unwrap();
    f.set("/show", Reply::MovedTo("/target"));
    yanrr::fetch::refresh_feed(&app.state, feed_id)
        .await
        .unwrap();
    let after = json(app.post("/api/entries", json!({})).await).await;
    let new_id = after["data"][0]["entries"]["id"].as_str().unwrap();
    assert_ne!(old_id, new_id);
    let answer = json(app.post(API, json!({"entryId":new_id})).await).await;
    assert_eq!(answer["data"]["status"], "completed");
    assert_eq!(answer["data"]["speakersPending"], true);
    assert!(yanrr::transcription::run_next(&app.state).await.unwrap());
    assert!(!yanrr::transcription::run_next(&app.state).await.unwrap());
    assert_eq!(f.requests(SUBMIT).len(), 1);
}

#[tokio::test]
async fn moved_subscribers_rules_apply_to_the_first_target_refresh() {
    let f = Fixtures::spawn().await;
    let app = server(f.url(""), "secret".into()).await;
    episode(&app, &f, AUDIO, 4).await;
    let source = json(app.post("/api/entries", json!({})).await).await;
    let feed_id = source["data"][0]["feeds"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    f.set(
        "/target",
        Reply::Body(json_feed(json!([{"id":"previous","title":"old"}]))),
    );
    yanrr::fetch::add_feed(&app.state, &f.url("/target"))
        .await
        .unwrap();
    let rule = json!({"name":"Podcast","condition":[],"result":{"transcription":true,"star":true}});
    assert!(
        app.put("/api/actions", json!({"rules":[rule]}))
            .await
            .status()
            .is_success()
    );
    let new =
        json!({"id":"second","title":"New","attachments":[{"url":AUDIO,"mime_type":"audio/mpeg"}]});
    f.set("/target", Reply::Body(json_feed(json!([new]))));
    f.set("/show", Reply::MovedTo("/target"));
    yanrr::fetch::refresh_feed(&app.state, feed_id)
        .await
        .unwrap();
    assert_eq!(job(&app).await.0, "queued");
    let stars = json(app.post("/api/entries", json!({"isCollection":true})).await).await;
    assert_eq!(stars["data"][0]["entries"]["title"], "New");
}
