//! The plan end to end against the local stub (`stub.rs`): sign-in, the one
//! refresher, the door's routing and both of its paths, and sign-out. Nothing
//! here reaches OpenAI.

use std::sync::Arc;

use super::stub::{Stub, CLIENT_ID, CODE, EMAIL};
use super::*;
use crate::virtues_api::client::{BearerClient, StreamOutcome};

fn http() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn query(url: &str) -> std::collections::HashMap<String, String> {
    reqwest::Url::parse(url).unwrap().query_pairs().into_owned().collect()
}

/// Sign in through the stub as the app would: start, let the browser carry
/// the URL to "OpenAI", and relay the callback.
async fn sign_in(pool: &PgPool, stub: &Stub) -> Connected {
    let started = start_sign_in(pool, &stub.endpoints()).await.unwrap();
    stub.sign_in_started(&started.auth_url);
    finish_sign_in(
        pool,
        &http(),
        &stub.endpoints(),
        FinishRequest {
            code: CODE.into(),
            state: started.state,
            client_id: Some(CLIENT_ID.into()),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

async fn stored(pool: &PgPool) -> (String, Secrets) {
    let (id, sealed): (String, String) = sqlx::query_as(
        "SELECT id, secrets_ciphertext FROM credentials WHERE kind = 'source' AND key = $1 \
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .fetch_one(pool)
    .await
    .unwrap();
    (id.clone(), open(&sealed).unwrap())
}

async fn restore(pool: &PgPool, secrets: &Secrets) {
    let (id, _) = stored(pool).await;
    sqlx::query("UPDATE credentials SET secrets_ciphertext = $2 WHERE id = $1")
        .bind(id)
        .bind(seal(secrets).unwrap())
        .execute(pool)
        .await
        .unwrap();
}

/// Make the stored access token one that has run out.
async fn expire(pool: &PgPool) {
    let (_, mut secrets) = stored(pool).await;
    secrets.access_expires_at = chrono::Utc::now().timestamp() - 10;
    restore(pool, &secrets).await;
}

/// A virtues-api stand-in that answers every call as itself and counts them.
async fn wallet() -> (String, Arc<std::sync::atomic::AtomicU32>) {
    let hits = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = hits.clone();
    let app = axum::Router::new().fallback(move || {
        let counted = counted.clone();
        async move {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Json(json!({ "served_by": "virtues-api", "choices": [{ "message": { "content": "from the wallet" } }] }))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, hits)
}

async fn door(pool: &PgPool, stub: &Stub) -> (BearerClient, Arc<std::sync::atomic::AtomicU32>) {
    let (wallet_url, hits) = wallet().await;
    (
        BearerClient::for_tests(pool.clone(), &wallet_url, stub.endpoints()),
        hits,
    )
}

fn our_model(slot: ModelSlot) -> String {
    crate::api::model_catalog::model_for_slot(slot)
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_sign_in_stores_the_plan_and_the_next_one_reuses_its_client(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;

    let first = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    let q = query(&first.auth_url);
    assert_eq!(q["client_id"], oauth::REGISTRATION_CLIENT_ID);
    assert!(q["ext_agent_host_id"].starts_with("urn:uuid:"));
    let host = q["ext_agent_host_id"].clone();
    stub.sign_in_started(&first.auth_url);

    let connected = finish_sign_in(
        &pool,
        &http(),
        &stub.endpoints(),
        FinishRequest {
            code: CODE.into(),
            state: first.state.clone(),
            client_id: Some(CLIENT_ID.into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        connected,
        Connected {
            connected: true,
            email: Some(EMAIL.into()),
            plan: Some("plus".into()),
            confirmation_due: true,
        }
    );

    let plan = load(&pool).await.unwrap().expect("the plan is stored");
    assert!(plan.signed_in);
    assert_eq!(plan.client_id, CLIENT_ID);
    let slugs: Vec<&str> = plan.models.iter().map(|m| m.slug.as_str()).collect();
    assert_eq!(
        slugs,
        ["plan-sol", "plan-luna"],
        "only models marked for display, in OpenAI's order"
    );
    for slot in TEXT_SLOTS {
        assert!(
            slugs.contains(&plan.slot_models[slot.as_str()].as_str()),
            "{} has a listed model",
            slot.as_str()
        );
    }
    let (_, secrets) = stored(&pool).await;
    assert_eq!(secrets.refresh_token.as_deref(), Some("rt-1"));
    let (expires_at,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("SELECT expires_at FROM credentials WHERE kind = 'source' AND key = $1")
            .bind(SOURCE_KEY)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        expires_at.is_none(),
        "an hour-long token must not read as a sign-in about to end"
    );

    assert_eq!(route_for_checked(&pool, None).await.unwrap(), Route::ChatgptPlan);
    assert_eq!(
        route_for_checked(&pool, Some(ModelSlot::Lite)).await.unwrap(),
        Route::ChatgptPlan
    );
    assert_eq!(
        route_for_checked(&pool, Some(ModelSlot::Image)).await.unwrap(),
        Route::Wallet
    );
    assert_eq!(
        route_for_checked(&pool, Some(ModelSlot::Omni)).await.unwrap(),
        Route::Wallet
    );
    assert!(
        crate::api::getting_started::ai_connected(&pool).await,
        "connect_ai counts a signed-in plan"
    );
    let started = crate::api::getting_started::compute(&pool).await.unwrap();
    assert!(started.ai_connected);
    let step = started.step("connect_ai").unwrap();
    assert_eq!(step.via, Some("chatgpt_plan"));
    assert_eq!(step.status, crate::api::getting_started::StepStatus::Done);
    let setup = crate::api::box_status::compute_setup_state(&pool).await.unwrap();
    assert!(
        !setup
            .setup
            .iter()
            .chain(setup.onboarding.iter())
            .any(|s| s.id == "first_source" && s.done),
        "a ChatGPT plan is not a data source"
    );

    // The state was redeemed.
    let again = finish_sign_in(
        &pool,
        &http(),
        &stub.endpoints(),
        FinishRequest {
            code: CODE.into(),
            state: first.state,
            client_id: Some(CLIENT_ID.into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(again.unwrap_err().status, StatusCode::BAD_REQUEST);

    // A second sign-in reuses the registered client and the host id.
    let second = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    let q = query(&second.auth_url);
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["ext_agent_host_id"], host);
    assert_eq!(q["login_hint"], EMAIL);
    assert!(!q.contains_key("agent_name_hint"));
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_sign_in_that_cannot_finish_stores_nothing(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    let finish = |state: String, code: &str, client_id: Option<&str>| {
        let (pool, endpoints) = (pool.clone(), stub.endpoints());
        let req = FinishRequest {
            code: code.into(),
            state,
            client_id: client_id.map(str::to_string),
            ..Default::default()
        };
        async move { finish_sign_in(&pool, &http(), &endpoints, req).await }
    };

    let unknown = finish("no-such-state".into(), CODE, Some(CLIENT_ID)).await.unwrap_err();
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);

    // A first registration's callback must carry the issued client id.
    let started = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    stub.sign_in_started(&started.auth_url);
    let no_client = finish(started.state, CODE, None).await.unwrap_err();
    assert!(no_client.message.contains("client id"), "{}", no_client.message);
    let started = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    let registration_id = finish(started.state, CODE, Some(oauth::REGISTRATION_CLIENT_ID))
        .await
        .unwrap_err();
    assert!(registration_id.message.contains("client id"));

    // A code OpenAI does not accept.
    let started = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    stub.sign_in_started(&started.auth_url);
    assert_eq!(
        finish(started.state, "code-wrong", Some(CLIENT_ID))
            .await
            .unwrap_err()
            .status,
        StatusCode::BAD_REQUEST
    );

    // Signed in, but plan use was not allowed.
    stub.with(|s| s.scope = "openid profile email offline_access".into());
    let started = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    stub.sign_in_started(&started.auth_url);
    let no_plan = finish(started.state, CODE, Some(CLIENT_ID)).await.unwrap_err();
    assert!(no_plan.message.contains("didn't allow"), "{}", no_plan.message);

    // An ID token minted for another sign-in's nonce.
    stub.with(|s| s.scope = oauth::SCOPES.into());
    let started = start_sign_in(&pool, &stub.endpoints()).await.unwrap();
    stub.with(|s| s.nonce = "some-other-nonce".into());
    let wrong_nonce = finish(started.state, CODE, Some(CLIENT_ID)).await.unwrap_err();
    assert!(wrong_nonce.message.contains("verify"), "{}", wrong_nonce.message);

    assert!(load(&pool).await.unwrap().is_none());
    assert_eq!(route_for_checked(&pool, None).await.unwrap(), Route::Wallet);
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn the_token_is_refreshed_once_and_its_replacement_kept(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    let endpoints = stub.endpoints();

    // A fresh token is handed out as it is.
    assert_eq!(access_token(&pool, &http(), &endpoints, None).await.unwrap(), "at-1");
    assert_eq!(stub.with(|s| s.refreshes), 0);

    // Two processes find it expired at once. One refreshes; the other waits
    // on the row and reads what the first stored.
    stub.with(|s| s.scope = format!("{} test.refreshed", oauth::SCOPES));
    expire(&pool).await;
    let (one, two) = (http(), http());
    let (a, b) = tokio::join!(
        access_token(&pool, &one, &endpoints, None),
        access_token(&pool, &two, &endpoints, None)
    );
    assert_eq!(a.unwrap(), "at-2");
    assert_eq!(b.unwrap(), "at-2");
    assert_eq!(stub.with(|s| s.refreshes), 1, "a refresh token is spent once");
    let (_, secrets) = stored(&pool).await;
    assert_eq!(
        secrets.refresh_token.as_deref(),
        Some("rt-2"),
        "the replacement refresh token is kept"
    );
    assert!(
        secrets.id_token.is_some(),
        "the ID token survives a refresh that returns none"
    );
    let scopes: Value = sqlx::query_scalar("SELECT metadata->'scopes' FROM credentials WHERE kind = 'source' AND key = $1")
        .bind(SOURCE_KEY)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        scopes.as_array().unwrap().iter().any(|s| s == "test.refreshed"),
        "the refreshed grant's scopes are stored with its tokens: {scopes}"
    );

    // A token another process already replaced is not refreshed again.
    assert_eq!(
        access_token(&pool, &http(), &endpoints, Some("at-1")).await.unwrap(),
        "at-2"
    );
    assert_eq!(stub.with(|s| s.refreshes), 1);

    // A refresh token OpenAI no longer takes ends the sign-in.
    stub.with(|s| s.refresh = "rt-spent-elsewhere".into());
    expire(&pool).await;
    match access_token(&pool, &http(), &endpoints, None).await {
        Err(TokenError::Plan(failure)) => assert_eq!(failure.message, responses::SIGN_IN_AGAIN),
        other => panic!("expected the sign-in to end, got {other:?}"),
    }
    let plan = load(&pool).await.unwrap().expect("the row stays in charge of text");
    assert!(!plan.signed_in);
    let (_, sealed): (String, String) =
        sqlx::query_as("SELECT status, secrets_ciphertext FROM credentials WHERE kind = 'source' AND key = $1")
            .bind(SOURCE_KEY)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(open(&sealed).is_err(), "the unusable tokens are gone");
    assert_eq!(
        route_for_checked(&pool, None).await.unwrap(),
        Route::ChatgptPlan,
        "text does not move to the wallet"
    );
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_background_call_goes_to_the_plan_and_is_recorded(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    let (client, wallet_hits) = door(&pool, &stub).await;
    let client = client.with_feature("day_summary");

    let body = json!({
        "model": our_model(ModelSlot::Lite),
        "messages": [
            { "role": "system", "content": "Write a title." },
            { "role": "user", "content": "The day's evidence." },
        ],
        "temperature": 0.3,
        "response_format": { "type": "json_schema", "json_schema": { "name": "title", "schema": { "type": "object" } } },
    });
    let resp = client.post_json("/v1/ai/chat/completions", &body).await.unwrap();
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert_eq!(
        resp.body["choices"][0]["message"]["content"],
        "{\"title\":\"A quiet day\"}"
    );
    assert_eq!(wallet_hits.load(std::sync::atomic::Ordering::SeqCst), 0);

    let plan = load(&pool).await.unwrap().unwrap();
    let sent = stub.with(|s| s.requests.last().cloned().unwrap());
    assert_eq!(sent["model"], json!(plan.slot_models["lite"]));
    assert_eq!(sent["store"], false);
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["instructions"], "Write a title.");
    assert_eq!(sent["text"]["format"]["type"], "json_schema");
    assert!(sent.get("temperature").is_none());

    let (route, model, prompt, completion, reasoning, cost, feature): (String, String, i64, i64, i64, i64, String) =
        sqlx::query_as(
            "SELECT route, model, prompt_tokens, completion_tokens, reasoning_tokens, cost_micros, feature \
               FROM app_ai_calls",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(route, "chatgpt_plan");
    assert_eq!(model, plan.slot_models["lite"]);
    assert_eq!((prompt, completion, reasoning), (100, 7, 2));
    assert_eq!(cost, 0, "0 meaning unknown: the plan reports no price");
    assert_eq!(feature, "day_summary");
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_tool_call_round_trip_streams_through_the_chat_reader(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    let (client, _) = door(&pool, &stub).await;
    let config = crate::agent::LlmConfig { client };
    let tools = vec![json!({ "type": "function", "function": {
        "name": "sql_query", "description": "Query the record.",
        "parameters": { "type": "object", "properties": { "q": { "type": "string" } } },
    } })];
    let model = our_model(ModelSlot::Standard);
    let mut messages = vec![
        json!({ "role": "system", "content": "You answer from the record." }),
        json!({ "role": "user", "content": "How far did I walk?" }),
    ];

    let step = crate::agent::stream::stream_llm_response(
        &config,
        &model,
        &messages,
        &tools,
        None,
        None,
        None,
        Default::default(),
        None,
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(step.finish_reason, crate::agent::StepReason::ToolCalls);
    assert_eq!(step.tool_calls.len(), 1);
    assert_eq!(step.tool_calls[0].id, "call_test");
    assert_eq!(step.tool_calls[0].arguments, json!({ "q": "steps" }));
    assert_eq!(step.reasoning_details[0]["data"], "enc-test");

    messages.push(json!({
        "role": "assistant",
        "content": step.content,
        "reasoning_details": step.reasoning_details,
        "tool_calls": [{ "id": "call_test", "type": "function",
                         "function": { "name": "sql_query", "arguments": "{\"q\":\"steps\"}" } }],
    }));
    messages.push(json!({ "role": "tool", "tool_call_id": "call_test", "content": "[{\"km\": 4}]" }));
    let answer = crate::agent::stream::stream_llm_response(
        &config,
        &model,
        &messages,
        &tools,
        None,
        None,
        None,
        Default::default(),
        None,
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(answer.content, "You walked 4 km.");
    assert_eq!(answer.usage.unwrap().prompt_tokens, 100);

    let sent = stub.with(|s| s.requests[1].clone());
    let input = sent["input"].as_array().unwrap();
    assert!(input
        .iter()
        .any(|i| i["type"] == "reasoning" && i["encrypted_content"] == "enc-test"));
    assert!(input
        .iter()
        .any(|i| i["type"] == "function_call" && i["call_id"] == "call_test"));
    assert!(input
        .iter()
        .any(|i| i["type"] == "function_call_output" && i["call_id"] == "call_test"));
    assert_eq!(sent["tools"][0]["name"], "sql_query");
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_401_refreshes_and_asks_once_more_and_a_second_ends_the_sign_in(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    let (client, _) = door(&pool, &stub).await;
    let body = json!({ "model": our_model(ModelSlot::Standard), "messages": [{ "role": "user", "content": "Hi" }] });

    // The stored token has time left but the API no longer takes it.
    let (_, mut secrets) = stored(&pool).await;
    secrets.access_token = "at-revoked-early".into();
    restore(&pool, &secrets).await;
    let resp = client.post_json("/v1/ai/chat/completions", &body).await.unwrap();
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert_eq!(resp.body["choices"][0]["message"]["content"], "Hello from the plan.");
    assert_eq!(stub.with(|s| s.refreshes), 1);

    // Refused again with a renewed token: the sign-in has ended.
    stub.with(|s| s.refuse_every_token = true);
    let resp = client.post_json("/v1/ai/chat/completions", &body).await.unwrap();
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["error"]["message"], responses::SIGN_IN_AGAIN);
    assert!(!load(&pool).await.unwrap().unwrap().signed_in);

    // Until the person signs in again or disconnects, text is refused here,
    // without asking OpenAI or the wallet.
    stub.with(|s| s.refuse_every_token = false);
    let (refreshes, requests) = stub.with(|s| (s.refreshes, s.requests.len()));
    let resp = client.post_json("/v1/ai/chat/completions", &body).await.unwrap();
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["error"]["code"], "chatgpt_sign_in_ended");
    assert_eq!(stub.with(|s| (s.refreshes, s.requests.len())), (refreshes, requests));
    match client.stream("/v1/ai/chat/completions", &body).await.unwrap() {
        StreamOutcome::Error { status, body } => {
            assert_eq!(status, 401);
            assert!(body.contains("Sign in again"), "{body}");
        }
        StreamOutcome::Stream(_) => panic!("an ended sign-in must not stream"),
    }
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_usage_limit_is_the_plans_sentence_and_never_the_wallet(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    crate::virtues_api::renew::store_api_key(&pool, "vk-example")
        .await
        .unwrap();
    let (client, wallet_hits) = door(&pool, &stub).await;
    stub.with(|s| s.usage_limited = true);
    let body = json!({ "model": our_model(ModelSlot::Standard), "messages": [{ "role": "user", "content": "Hi" }] });

    let resp = client.post_json("/v1/ai/chat/completions", &body).await.unwrap();
    assert_eq!(resp.status, 429);
    let sentence = resp.body["error"]["message"].as_str().unwrap();
    assert!(sentence.contains(responses::USAGE_SETTINGS_URL), "{sentence}");

    match client.stream("/v1/ai/chat/completions", &body).await.unwrap() {
        StreamOutcome::Error { status, body } => {
            assert_eq!(status, 429);
            assert!(body.contains("usage limit"), "{body}");
        }
        StreamOutcome::Stream(_) => panic!("a refused call must not stream"),
    }
    assert_eq!(
        wallet_hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a plan's limit is not paid by the wallet"
    );
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn images_and_audio_never_go_to_the_plan(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    let (client, wallet_hits) = door(&pool, &stub).await;
    let image =
        json!({ "model": our_model(ModelSlot::Image), "messages": [{ "role": "user", "content": "A lake at dawn" }] });
    let audio = json!({ "model": our_model(ModelSlot::Standard), "messages": [{ "role": "user", "content": [
        { "type": "text", "text": "Transcribe this." },
        { "type": "input_audio", "input_audio": { "data": "AAAA", "format": "wav" } },
    ] }] });

    // No subscription and no key: refused, saying why.
    for body in [&image, &audio] {
        let resp = client.post_json("/v1/ai/chat/completions", body).await.unwrap();
        assert_eq!(resp.status, 402);
        assert_eq!(
            resp.body["error"]["code"],
            crate::virtues_api::client::CHATGPT_PLAN_TEXT_ONLY
        );
        let worded = crate::virtues_api::client::payment_required_message(&resp.body, "generate_image");
        assert!(worded.contains("ChatGPT plan"), "{worded}");
    }

    // A pinned image model is still an image model.
    sqlx::query("UPDATE app_assistant_profile SET image_model_id = 'someone/painter'")
        .execute(&pool)
        .await
        .unwrap();
    let pinned = json!({ "model": "someone/painter", "messages": [{ "role": "user", "content": "A lake" }] });
    assert_eq!(
        client
            .post_json("/v1/ai/chat/completions", &pinned)
            .await
            .unwrap()
            .status,
        402
    );

    // With a subscription, they go to the wallet.
    crate::virtues_api::renew::store_api_key(&pool, "vk-example")
        .await
        .unwrap();
    let resp = client.post_json("/v1/ai/chat/completions", &image).await.unwrap();
    assert_eq!(resp.body["served_by"], "virtues-api");
    assert_eq!(wallet_hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(stub.with(|s| s.requests.is_empty()), "nothing reached the plan");
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn signing_out_ends_the_session_and_keeps_the_registration(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;

    assert!(
        sign_out(&pool, &http(), &stub.endpoints()).await.unwrap(),
        "OpenAI confirmed"
    );
    assert_eq!(stub.with(|s| s.revoked.clone()), ["rt-1"]);
    assert!(load(&pool).await.unwrap().is_none());
    assert_eq!(route_for_checked(&pool, None).await.unwrap(), Route::Wallet);
    let (status, sealed, client): (String, String, Option<String>) = sqlx::query_as(
        "SELECT status, secrets_ciphertext, metadata->>'client_id' FROM credentials WHERE kind = 'source' AND key = $1",
    )
    .bind(SOURCE_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "revoked");
    let enc = crate::crypto::TokenEncryptor::from_env().unwrap();
    assert_eq!(enc.decrypt(&sealed).unwrap(), "{}", "the tokens are gone");
    assert_eq!(client.as_deref(), Some(CLIENT_ID), "the registration is remembered");
    assert_eq!(
        query(&start_sign_in(&pool, &stub.endpoints()).await.unwrap().auth_url)["client_id"],
        CLIENT_ID
    );

    // Nothing to sign out of is not an error.
    assert!(sign_out(&pool, &http(), &stub.endpoints()).await.unwrap());

    // OpenAI not answering: the server still forgets the tokens, and says
    // the revocation was not confirmed.
    sign_in(&pool, &stub).await;
    stub.with(|s| s.revoke_down = true);
    assert!(!sign_out(&pool, &http(), &stub.endpoints()).await.unwrap());
    assert!(load(&pool).await.unwrap().is_none());
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn the_status_names_each_slots_model_and_says_when_the_sign_in_ended(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    let endpoints = stub.endpoints();

    let none = status(&pool, &http(), &endpoints).await.unwrap();
    assert_eq!(none["connected"], false);
    assert_eq!(none["sign_in_ended"], false);
    assert_eq!(none["slot_models"], json!({}));

    sign_in(&pool, &stub).await;
    let on = status(&pool, &http(), &endpoints).await.unwrap();
    assert_eq!(on["connected"], true);
    assert_eq!(on["sign_in_ended"], false);
    assert_eq!(on["email"], EMAIL);
    assert_eq!(on["models"], json!(["plan-sol", "plan-luna"]));
    let plan = load(&pool).await.unwrap().unwrap();
    for slot in TEXT_SLOTS {
        let slug = &plan.slot_models[slot.as_str()];
        let shown = &on["slot_models"][slot.as_str()];
        assert_eq!(shown["slug"], slug.as_str(), "{slot:?}");
        let name = if slug == "plan-sol" { "Sol" } else { "Luna" };
        assert_eq!(shown["name"], name, "the picker shows the plan's own name for {slot:?}");
    }

    // A registration OpenAI no longer knows ends the sign-in at the next
    // refresh. The status says so, and the next sign-in registers anew.
    sqlx::query(
        "UPDATE credentials SET metadata = metadata || '{\"client_id\": \"oaiapp_gone\"}'::jsonb \
          WHERE kind = 'source' AND key = $1",
    )
    .bind(SOURCE_KEY)
    .execute(&pool)
    .await
    .unwrap();
    expire(&pool).await;
    let ended = status(&pool, &http(), &endpoints).await.unwrap();
    assert_eq!(ended["connected"], false);
    assert_eq!(ended["sign_in_ended"], true);
    assert_eq!(ended["email"], EMAIL);
    assert_eq!(ended["models"], json!([]));
    assert_eq!(ended["slot_models"], json!({}));
    assert_eq!(
        query(&start_sign_in(&pool, &endpoints).await.unwrap().auth_url)["client_id"],
        oauth::REGISTRATION_CLIENT_ID
    );
}

#[test]
fn the_slot_map_keeps_picks_and_otherwise_follows_the_catalog() {
    let models: Vec<PlanModel> = ["plan-sol", "plan-luna"]
        .iter()
        .map(|slug| PlanModel {
            slug: slug.to_string(),
            display_name: None,
            context_window: None,
        })
        .collect();
    let fresh = choose_slot_models(&models, &BTreeMap::new());
    for slot in TEXT_SLOTS {
        let ours = our_model(slot);
        let expected = ours
            .strip_prefix("openai/")
            .filter(|slug| models.iter().any(|m| m.slug == *slug))
            .unwrap_or("plan-sol");
        assert_eq!(fresh[slot.as_str()], expected, "{}", slot.as_str());
    }

    let kept = BTreeMap::from([
        ("deep".to_string(), "plan-luna".to_string()),
        ("lite".to_string(), "gone".to_string()),
    ]);
    let chosen = choose_slot_models(&models, &kept);
    assert_eq!(chosen["deep"], "plan-luna", "a pick still listed is kept");
    assert_ne!(chosen["lite"], "gone", "a pick no longer listed is replaced");
    assert!(choose_slot_models(&[], &kept).is_empty());
}

#[test]
fn a_model_in_no_slot_is_chat_and_takes_standards() {
    let plan = Plan {
        id: "x".into(),
        signed_in: true,
        client_id: CLIENT_ID.into(),
        email: None,
        plan: None,
        models: vec![
            PlanModel {
                slug: "plan-sol".into(),
                display_name: None,
                context_window: Some(272_000),
            },
            PlanModel {
                slug: "plan-luna".into(),
                display_name: None,
                context_window: None,
            },
        ],
        slot_models: BTreeMap::from([
            ("standard".to_string(), "plan-sol".to_string()),
            ("lite".to_string(), "plan-luna".to_string()),
        ]),
    };
    assert_eq!(plan.model_for(None, "someone/custom-chat").as_deref(), Some("plan-sol"));
    assert_eq!(plan.model_for(Some(ModelSlot::Lite), "x").as_deref(), Some("plan-luna"));
    assert_eq!(
        plan.model_for(Some(ModelSlot::Deep), "x").as_deref(),
        Some("plan-sol"),
        "an unmapped slot takes Standard's"
    );
    assert_eq!(
        plan.model_for(None, "plan-luna").as_deref(),
        Some("plan-luna"),
        "a plan model asked for by name stays"
    );
    assert_eq!(plan.context_window_for(None), Some(272_000));
    assert_eq!(plan.context_window_for(Some(ModelSlot::Lite)), None);
}

#[test]
fn media_and_the_media_slots_are_not_text() {
    assert!(is_text_slot(None));
    assert!(is_text_slot(Some(ModelSlot::Deep)));
    assert!(!is_text_slot(Some(ModelSlot::Image)));
    assert!(!is_text_slot(Some(ModelSlot::Omni)));

    let part = |p: Value| json!({ "messages": [{ "role": "user", "content": [p] }] });
    assert!(carries_media(&part(
        json!({ "type": "input_audio", "input_audio": { "data": "AA", "format": "wav" } })
    )));
    assert!(carries_media(&part(
        json!({ "type": "image_url", "image_url": { "url": "data:audio/wav;base64,AA" } })
    )));
    assert!(carries_media(&part(
        json!({ "type": "file", "file": { "file_data": "data:video/mp4;base64,AA" } })
    )));
    assert!(carries_media(
        &json!({ "messages": [], "modalities": ["image", "text"] })
    ));
    assert!(!carries_media(&part(
        json!({ "type": "image_url", "image_url": { "url": "data:image/png;base64,AA" } })
    )));
    assert!(!carries_media(
        &json!({ "messages": [{ "role": "user", "content": "hi" }] })
    ));
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn the_confirmation_is_due_once_per_server(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    let endpoints = stub.endpoints();
    assert!(!record_confirmation(&pool).await.unwrap(), "nothing to record it on");

    let connected = sign_in(&pool, &stub).await;
    assert!(connected.confirmation_due, "the first sign-in shows it");
    assert_eq!(status(&pool, &http(), &endpoints).await.unwrap()["confirmation_due"], true);

    assert!(record_confirmation(&pool).await.unwrap());
    assert_eq!(
        status(&pool, &http(), &endpoints).await.unwrap()["confirmation_due"],
        false,
        "every device reads it as seen"
    );

    // Signing out and in again is not a first sign-in.
    sign_out(&pool, &http(), &endpoints).await.unwrap();
    assert_eq!(status(&pool, &http(), &endpoints).await.unwrap()["confirmation_due"], false);
    let again = sign_in(&pool, &stub).await;
    assert!(!again.confirmation_due);
    assert_eq!(status(&pool, &http(), &endpoints).await.unwrap()["confirmation_due"], false);
}

/// Start a sign-in and relay a callback that carried `error` in place of a
/// code, as the app does.
async fn finish_with_error(pool: &PgPool, stub: &Stub, error: &str) -> Refused {
    let started = start_sign_in(pool, &stub.endpoints()).await.unwrap();
    finish_sign_in(
        pool,
        &http(),
        &stub.endpoints(),
        FinishRequest {
            state: started.state,
            error: Some(error.into()),
            error_description: Some("The client is not recognized.".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err()
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_client_refused_at_authorize_is_forgotten_and_the_next_sign_in_registers(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    let saved_client = |pool: PgPool, stub: Stub| async move {
        query(&start_sign_in(&pool, &stub.endpoints()).await.unwrap().auth_url)["client_id"].clone()
    };

    sign_in(&pool, &stub).await;
    assert_eq!(saved_client(pool.clone(), stub.clone()).await, CLIENT_ID);

    // A refusal that says nothing about the registration keeps it.
    let denied = finish_with_error(&pool, &stub, "access_denied").await;
    assert_eq!(denied.status, StatusCode::BAD_REQUEST);
    assert!(denied.message.contains("didn't allow"), "{}", denied.message);
    let other = finish_with_error(&pool, &stub, "temporarily_unavailable").await;
    assert!(other.message.contains("The client is not recognized."), "{}", other.message);
    assert_eq!(saved_client(pool.clone(), stub.clone()).await, CLIENT_ID);

    // A callback for no attempt of ours changes nothing.
    let stale = finish_sign_in(
        &pool,
        &http(),
        &stub.endpoints(),
        FinishRequest {
            state: "no-such-state".into(),
            error: Some("unauthorized_client".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(stale.message.contains("expired"), "{}", stale.message);
    assert_eq!(saved_client(pool.clone(), stub.clone()).await, CLIENT_ID);

    for code in DEAD_REGISTRATION {
        let dead = finish_with_error(&pool, &stub, code).await;
        assert_eq!(dead.status, StatusCode::BAD_REQUEST, "{code}");
        assert!(dead.message.contains("register again"), "{code}: {}", dead.message);
        assert_eq!(
            saved_client(pool.clone(), stub.clone()).await,
            oauth::REGISTRATION_CLIENT_ID,
            "{code}: the next sign-in registers a new client"
        );
        // Signed in still: only the registration is forgotten, so text keeps
        // going to the plan until the person signs in again or out.
        assert!(load(&pool).await.unwrap().unwrap().signed_in);
        sqlx::query(
            "UPDATE credentials SET metadata = metadata || jsonb_build_object('client_id', $2::text) \
              WHERE kind = 'source' AND key = $1",
        )
        .bind(SOURCE_KEY)
        .bind(CLIENT_ID)
        .execute(&pool)
        .await
        .unwrap();
    }

    // The registration that comes back is the one stored with it.
    sqlx::query("UPDATE credentials SET metadata = metadata - 'client_id' WHERE kind = 'source' AND key = $1")
        .bind(SOURCE_KEY)
        .execute(&pool)
        .await
        .unwrap();
    sign_in(&pool, &stub).await;
    assert_eq!(saved_client(pool.clone(), stub.clone()).await, CLIENT_ID);
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn signing_out_during_a_refresh_revokes_the_token_the_refresh_stored(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    sign_in(&pool, &stub).await;
    expire(&pool).await;

    let refreshing = {
        let (pool, endpoints) = (pool.clone(), stub.endpoints());
        tokio::spawn(async move { access_token(&pool, &http(), &endpoints, None).await })
    };
    // Sign out only once the refresh holds the row and OpenAI is answering it.
    let waited = std::time::Instant::now();
    while stub.with(|s| s.refreshes_begun) == 0 {
        assert!(waited.elapsed() < std::time::Duration::from_secs(10), "the refresh never began");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(sign_out(&pool, &http(), &stub.endpoints()).await.unwrap());

    assert_eq!(refreshing.await.unwrap().unwrap(), "at-2", "the refresh finished first");
    let (revoked, live) = stub.with(|s| (s.revoked.clone(), s.refresh.clone()));
    assert_eq!(live, "rt-2");
    assert_eq!(revoked, ["rt-2"], "the rotated refresh token is the one revoked");
    assert!(load(&pool).await.unwrap().is_none());
    match access_token(&pool, &http(), &stub.endpoints(), None).await {
        Err(TokenError::Plan(failure)) => assert_eq!(failure.code, "chatgpt_sign_in_ended"),
        other => panic!("no token after sign-out, got {other:?}"),
    }
}

#[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
async fn a_recorder_labels_a_call_where_the_door_sends_it(pool: PgPool) {
    crate::credentials::ensure_test_key();
    let stub = Stub::start().await;
    let chat = our_model(ModelSlot::Standard);
    assert_eq!(
        answered_by_checked(&pool, &chat, false).await.unwrap(),
        Answered { route: Route::Wallet, model: chat.clone() }
    );

    sign_in(&pool, &stub).await;
    let plan = load(&pool).await.unwrap().unwrap();
    assert_eq!(
        answered_by_checked(&pool, &chat, false).await.unwrap(),
        Answered { route: Route::ChatgptPlan, model: plan.slot_models["standard"].clone() }
    );
    let lite = our_model(ModelSlot::Lite);
    assert_eq!(
        answered_by_checked(&pool, &lite, false).await.unwrap().model,
        plan.slot_models["lite"]
    );
    assert_eq!(
        answered_by_checked(&pool, &chat, true).await.unwrap(),
        Answered { route: Route::Wallet, model: chat.clone() },
        "audio goes where it would without a plan"
    );
    let image = our_model(ModelSlot::Image);
    assert_eq!(answered_by_checked(&pool, &image, false).await.unwrap().route, Route::Wallet);

    // A pin is read as the door reads it.
    sqlx::query("UPDATE app_assistant_profile SET image_model_id = 'someone/painter'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        answered_by_checked(&pool, "someone/painter", false).await.unwrap().route,
        Route::Wallet
    );
}

#[test]
fn messages_with_audio_or_video_carry_media() {
    let audio = [json!({ "role": "user", "content": [
        { "type": "text", "text": "Listen." },
        { "type": "input_audio", "input_audio": { "data": "AA", "format": "wav" } },
    ] })];
    assert!(messages_carry_media(&audio));
    let text = [
        json!({ "role": "system", "content": "s" }),
        json!({ "role": "user", "content": [{ "type": "image_url", "image_url": { "url": "data:image/png;base64,AA" } }] }),
    ];
    assert!(!messages_carry_media(&text));
    assert!(plan_answers(None, false));
    assert!(!plan_answers(None, true));
    assert!(!plan_answers(Some(ModelSlot::Image), false));
}
