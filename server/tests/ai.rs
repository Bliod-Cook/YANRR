mod common;

use std::{collections::HashMap, time::Duration};

use common::{
    AI_FAILURE, AI_PATH, Fixtures, PASSWORD, Recorded, Reply, TestApp, assert_error, create_inbox,
    deliver, fake_ai, json, json_feed, subscribe,
};
use reqwest::header;
use serde_json::{Value, json};

/// A signed-in app whose AI is faked by `fixtures`, following the JSON Feed `items` at `/feed.json`.
async fn following(fixtures: &Fixtures, items: Value) -> TestApp {
    let ai = fake_ai(fixtures);
    let app = TestApp::spawn_with(|config| config.ai = Some(ai)).await;
    fixtures.set("/feed.json", Reply::Body(json_feed(items)));
    app.sign_up("alice@example.com").await;
    subscribe(&app, &fixtures.url("/feed.json"), json!({})).await;
    app
}

/// The translations a batch streams, by entry id.
async fn translate(app: &TestApp, body: Value) -> HashMap<String, Value> {
    let response = app.post("/api/ai/translation/batch", body).await;
    assert_eq!(response.headers()["content-type"], "application/x-ndjson");
    let lines = response.text().await.unwrap();
    lines
        .lines()
        .map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            (
                line["id"].as_str().unwrap().to_string(),
                line["data"].clone(),
            )
        })
        .collect()
}

/// What the model was asked to translate.
fn texts(request: &Recorded) -> Value {
    let request: Value = serde_json::from_str(&request.body).unwrap();
    serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap()
}

/// The id of the newest entry with `guid` on the user's timeline.
async fn entry_id(app: &TestApp, guid: &str) -> String {
    let items = json(app.post("/api/entries", json!({})).await).await;
    let items = items["data"].as_array().unwrap();
    let item = items.iter().find(|item| item["entries"]["guid"] == guid);
    item.unwrap()["entries"]["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn ai_needs_configuring() {
    let app = TestApp::spawn().await;
    app.sign_up("alice@example.com").await;

    let summary = app.get("/api/ai/summary?id=1&language=en").await;
    let batch = json!({ "ids": ["1"], "language": "en", "fields": "title" });
    let batch = app.post("/api/ai/translation/batch", batch).await;

    assert_error(summary, 403, 5).await;
    assert_error(batch, 403, 5).await;
}

#[tokio::test]
async fn batch_lines_arrive_while_later_ones_are_translated() {
    let fixtures = Fixtures::spawn().await;
    let items = json!([
        { "id": "quick", "title": "Quick" },
        { "id": "slow", "title": "Please hang" },
    ]);
    let app = following(&fixtures, items).await;
    let quick = entry_id(&app, "quick").await;
    let slow = entry_id(&app, "slow").await;

    // Asking for gzip alone, as mobile clients do, gets the compression the server offers.
    let batch = json!({ "ids": [quick, slow], "language": "ja", "fields": "title" });
    let mut response = app
        .client
        .post(format!("{}/api/ai/translation/batch", app.url))
        .header(header::ACCEPT_ENCODING, "gzip")
        .json(&batch)
        .send()
        .await
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(5), response.chunk())
        .await
        .expect("the first line arrives before the second is translated");

    let line: Value = serde_json::from_slice(&first.unwrap().unwrap()).unwrap();
    assert_eq!(
        line,
        json!({ "id": quick, "data": { "title": "T: Quick" } })
    );
}

#[tokio::test]
async fn summaries_are_made_once_per_text() {
    let fixtures = Fixtures::spawn().await;
    let item = json!([{
        "id": "rust",
        "title": "Rust 2.0",
        "url": common::article(&fixtures),
        "content_html": "<p>Rust 2.0 is <b>out</b>.</p><p>Upgrade now.</p>",
    }]);
    let app = following(&fixtures, item).await;
    let id = entry_id(&app, "rust").await;

    let path = format!("/api/ai/summary?id={id}&language=ja&target=content");
    let summary = json(app.get(&path).await).await;

    let expected = "Summary: Rust 2.0\n\nRust 2.0 is out.\nUpgrade now.\n\n---\n\
        Write the summary in Japanese. 要約は日本語で書いてください。";
    assert_eq!(summary, json!({ "code": 0, "data": expected }));
    let requests = fixtures.requests(AI_PATH);
    assert_eq!(requests[0].authorization.as_deref(), Some("Bearer ai-key"));
    let request: Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(request["model"], "test-model");
    let prompt = request["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("Japanese"));
    assert_eq!(json(app.get(&path).await).await, summary);
    assert_eq!(fixtures.requests(AI_PATH).len(), 1);

    let path = format!("/api/ai/summary?id={id}&language=ja&target=readabilityContent");
    let readable = json(app.get(&path).await).await;
    let readable = readable["data"].as_str().unwrap();
    assert!(readable.contains("keeps every subscription in sync"));
    assert!(!readable.contains("About this site"));
    assert_eq!(fixtures.requests(AI_PATH).len(), 2);
    let unknown = app.get("/api/ai/summary?id=1&language=ja").await;
    assert_error(unknown, 404, 3000).await;
}

#[tokio::test]
async fn batches_stream_a_line_per_translated_entry() {
    let fixtures = Fixtures::spawn().await;
    let items = json!([
        { "id": "hello", "title": "Hello", "summary": "A greeting", "content_text": "Hello there" },
        { "id": "broken", "title": "Please fail", "content_text": "Broken" },
    ]);
    let app = following(&fixtures, items).await;
    let secret = create_inbox(&app, "news").await;
    let mail = json!({ "guid": "mail", "publishedAt": "2026-10-01T08:00:00Z", "title": "Mail" });
    deliver(&app, &secret, mail).await;
    let hello = entry_id(&app, "hello").await;
    let broken = entry_id(&app, "broken").await;
    let mail = entry_id(&app, "mail").await;

    let batch = json!({
        "ids": [hello, broken, mail, "1"],
        "language": "zh-CN",
        "fields": "title,description",
        "mode": "bilingual",
        "part": "0",
    });
    let lines = translate(&app, batch).await;

    assert_eq!(lines.len(), 2);
    let greeting = json!({ "title": "T: Hello", "description": "T: A greeting" });
    assert_eq!(lines[&hello], greeting);
    assert_eq!(lines[&mail], json!({ "title": "T: Mail" }));
    let requests = fixtures.requests(AI_PATH);
    assert_eq!(requests.len(), 3);
    assert!(
        requests
            .iter()
            .any(|request| texts(request) == json!(["Hello", "A greeting"]))
    );

    // A rule rewriting the title makes a new text to translate; the description is still known.
    let rewrite = json!({ "rewriteRules": [{ "from": "Hello", "to": "Hi" }] });
    let rules = json!([{ "name": "Hi", "condition": [], "result": rewrite }]);
    app.put("/api/actions", json!({ "rules": rules })).await;
    let batch = json!({ "ids": [hello], "language": "zh-CN", "fields": "title,description" });
    let lines = translate(&app, batch).await;

    let greeting = json!({ "title": "T: Hi", "description": "T: A greeting" });
    assert_eq!(lines[&hello], greeting);
    let requests = fixtures.requests(AI_PATH);
    assert_eq!(requests.len(), 4);
    assert_eq!(texts(&requests[3]), json!(["Hi"]));
    let unknown = json!({ "ids": [hello], "language": "zh-CN", "fields": "title,author" });
    let unknown = app.post("/api/ai/translation/batch", unknown).await;
    assert_error(unknown, 400, 4).await;
}

#[tokio::test]
async fn model_failures_are_not_shown_to_clients() {
    let fixtures = Fixtures::spawn().await;
    let item = json!([{ "id": "post", "title": "Post", "content_html": "<p>Please fail</p>" }]);
    let app = following(&fixtures, item).await;
    let id = entry_id(&app, "post").await;

    let summary = app
        .get(&format!("/api/ai/summary?id={id}&language=en"))
        .await;

    assert_eq!(summary.status(), 500);
    let summary = json(summary).await;
    assert_eq!(summary["code"], 1005);
    assert!(!summary["message"].as_str().unwrap().contains(AI_FAILURE));
}

#[tokio::test]
async fn summaries_are_cached_per_model() {
    let fixtures = Fixtures::spawn().await;
    let item = json!([{ "id": "post", "title": "Post", "content_html": "<p>Body</p>" }]);
    let app = following(&fixtures, item).await;
    let path = format!(
        "/api/ai/summary?id={}&language=en",
        entry_id(&app, "post").await
    );
    app.get(&path).await;

    // The same database, summarized by another model
    let database = app.state.config.database.url.clone();
    let mut ai = fake_ai(&fixtures);
    ai.model = "other-model".into();
    let other = TestApp::spawn_with(|config| {
        config.database.url = database;
        config.ai = Some(ai);
    })
    .await;
    let sign_in = json!({ "email": "alice@example.com", "password": PASSWORD });
    other.post("/api/better-auth/sign-in/email", sign_in).await;
    other.get(&path).await;
    app.get(&path).await;

    let models: Vec<_> = fixtures
        .requests(AI_PATH)
        .iter()
        .map(|request| serde_json::from_str::<Value>(&request.body).unwrap()["model"].clone())
        .collect();
    assert_eq!(models, ["test-model", "other-model"]);
}

#[tokio::test]
async fn a_long_article_is_summarized_from_its_start() {
    let fixtures = Fixtures::spawn().await;
    let content = format!("<p>{}</p>", "a".repeat(40 << 10));
    let item = json!([{ "id": "long", "title": "Long", "content_html": content }]);
    let app = following(&fixtures, item).await;
    let id = entry_id(&app, "long").await;

    app.get(&format!("/api/ai/summary?id={id}&language=en"))
        .await;

    let request: Value = serde_json::from_str(&fixtures.requests(AI_PATH)[0].body).unwrap();
    let content = request["messages"][1]["content"].as_str().unwrap();
    let article = content
        .strip_suffix("\n\n---\nWrite the summary in English.")
        .unwrap();
    assert_eq!(article.len(), 32 << 10);
    assert!(article.starts_with("Long\n\naaa"));
}

#[tokio::test]
async fn only_articles_long_enough_are_summarized_as_key_points() {
    let fixtures = Fixtures::spawn().await;
    // A Chinese character counts as half a word: 250 of them are short, 400 long.
    let items = json!([
        { "id": "words", "content_html": format!("<p>{}</p>", "word ".repeat(200)) },
        { "id": "short", "content_html": format!("<p>{}</p>", "字".repeat(250)) },
        { "id": "long", "content_html": format!("<p>{}</p>", "字".repeat(400)) },
    ]);
    let app = following(&fixtures, items).await;

    let mut lists = HashMap::new();
    for guid in ["words", "short", "long"] {
        let id = entry_id(&app, guid).await;
        app.get(&format!("/api/ai/summary?id={id}&language=en"))
            .await;
        let request = fixtures.requests(AI_PATH).pop().unwrap();
        let request: Value = serde_json::from_str(&request.body).unwrap();
        let prompt = request["messages"][0]["content"].as_str().unwrap();
        lists.insert(guid, prompt.contains("Markdown list"));
    }

    let expected = HashMap::from([("words", true), ("short", false), ("long", true)]);
    assert_eq!(lists, expected);
}

#[tokio::test]
async fn long_content_is_translated_a_few_runs_at_a_time() {
    let fixtures = Fixtures::spawn().await;
    // Two of them fit in one call, three don't.
    let paragraphs: Vec<_> = (1..=3)
        .map(|n| format!("{n} {}", ["word"; 300].join(" ")))
        .collect();
    let content: String = paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect();
    let item = json!([{ "id": "long", "title": "Long", "content_html": content }]);
    let app = following(&fixtures, item).await;
    let id = entry_id(&app, "long").await;

    let batch =
        json!({ "ids": [id], "language": "ja", "fields": "content", "mode": "translation-only" });
    let lines = translate(&app, batch).await;

    let translated: String = paragraphs
        .iter()
        .map(|p| format!("<p>T: {p}</p>"))
        .collect();
    assert_eq!(lines[&id], json!({ "content": translated }));
    let mut sizes: Vec<_> = fixtures
        .requests(AI_PATH)
        .iter()
        .map(|request| texts(request).as_array().unwrap().len())
        .collect();
    sizes.sort();
    assert_eq!(sizes, [1, 2]);
}

#[tokio::test]
async fn texts_the_model_merges_are_translated_again_in_halves() {
    let fixtures = Fixtures::spawn().await;
    let content = "<p>One</p><p>Two, merge</p><p>Three</p><p>Four</p>";
    let items = json!([
        { "id": "merged", "title": "Merged", "content_html": content },
        { "id": "split", "title": "Please split" },
    ]);
    let app = following(&fixtures, items).await;
    let merged = entry_id(&app, "merged").await;
    let split = entry_id(&app, "split").await;

    let batch = json!({
        "ids": [merged, split],
        "language": "ja",
        "fields": "title,content",
        "mode": "translation-only",
    });
    let lines = translate(&app, batch).await;

    let content = "<p>T: One</p><p>T: Two, merge</p><p>T: Three</p><p>T: Four</p>";
    assert_eq!(
        lines,
        HashMap::from([(merged, json!({ "title": "T: Merged", "content": content }))])
    );
    let asked: Vec<_> = fixtures.requests(AI_PATH).iter().map(texts).collect();
    for texts in [
        json!(["Merged", "One", "Two, merge", "Three", "Four"]),
        json!(["Merged", "One"]),
        json!(["Two, merge", "Three", "Four"]),
        // A text split even when alone can't be translated.
        json!(["Please split"]),
    ] {
        assert!(asked.contains(&texts), "{texts}");
    }
    assert_eq!(asked.len(), 4);
}

#[tokio::test]
async fn content_is_translated_beside_or_instead_of_the_original() {
    let fixtures = Fixtures::spawn().await;
    let content = r#"<h2>Features</h2><ul><li>Chat and <a href="https://example.com/">work</a> in the same workspace.</li></ul>"#;
    let item = json!([{ "id": "post", "title": "Post", "content_html": content }]);
    let app = following(&fixtures, item).await;
    let id = entry_id(&app, "post").await;

    let batch = |mode| json!({ "ids": [id], "language": "ja", "fields": "content", "mode": mode });
    let bilingual = translate(&app, batch("bilingual")).await;
    let translated = translate(&app, batch("translation-only")).await;

    let beside = concat!(
        "<h2>Features\u{2002}<span data-yanrr-translation=\"inline\">T: Features</span></h2>",
        r#"<ul><li>Chat and <a href="https://example.com/">work</a> in the same workspace.<br>"#,
        r#"<span data-yanrr-translation="block"><span>T: Chat and work in the same workspace.</span></span></li></ul>"#,
    );
    assert_eq!(bilingual[&id], json!({ "content": beside }));
    let instead = "<h2>T: Features</h2><ul><li>T: Chat and work in the same workspace.</li></ul>";
    assert_eq!(translated[&id], json!({ "content": instead }));
    assert_eq!(fixtures.requests(AI_PATH).len(), 1);
}
