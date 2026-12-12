use crate::request::{ConfigInfoParams, MergedCheckParams, WordParams};
use crate::response::{
    ConfigInfoParameter, ConfigInfoResponse, ConfigInfoRule, ConfigInfoSoftware, InfoResponse,
    LanguagesResponse, MaxTextLengthResponse, UserInfoResponse, VersionResponse, WordAddedResponse,
    WordDeletedResponse, WordMutationResponse, WordsResponse,
};
use crate::server::{AppState, MAX_TEXT_LENGTH};
use axum::extract::{Form, Query, State, rejection::FormRejection};
use axum::http::StatusCode;
use axum::response::Json;
use og_core::{CheckRequest, CheckResult, Language};
use std::sync::Arc;

type ApiError = (StatusCode, Json<serde_json::Value>);

fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(serde_json::json!({"error": message.into()})))
}

pub async fn handle_check(
    State(state): State<Arc<AppState>>,
    MergedCheckParams(params): MergedCheckParams,
) -> Result<Json<CheckResult>, (StatusCode, Json<serde_json::Value>)> {
    let text = match params.get_text() {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": "Missing 'text' parameter"})),
            ));
        }
    };

    if text.len() > MAX_TEXT_LENGTH {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("Text is too long. Maximum length is {} characters.", MAX_TEXT_LENGTH)
            })),
        ));
    }

    let auto_requested = params.language.eq_ignore_ascii_case("auto");
    let fallback_language = if auto_requested {
        Language::English
    } else {
        match params.get_language() {
            Some(l) => l,
            None => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "Missing or invalid 'language' parameter"})),
                ));
            }
        }
    };

    // Language detection, engine acquisition, and rule evaluation are all
    // CPU-heavy. A check costs tens of milliseconds, and the first build of a
    // language costs seconds (English ~4.7 s, German ~13.8 s); same-language
    // requests also park inside engine_for's OnceLock until that build
    // finishes. Running any of that inline in the async handler freezes a
    // Tokio worker for the duration; with one worker per core, a handful of
    // concurrent checks or one cold language stalls the whole runtime and
    // caps throughput at ~cores/avg-check-time (measured: the 52 req/s
    // ceiling in the Nov 2026 CI benchmark). Hand all of it to the blocking
    // pool so async workers stay free to accept and multiplex requests.
    let state_for_task = Arc::clone(&state);
    let result = tokio::task::spawn_blocking(move || {
        run_check(
            state_for_task,
            params,
            text,
            auto_requested,
            fallback_language,
        )
    })
    .await
    .map_err(|err| {
        tracing::error!("check task join error: {err}");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": "Check execution failed"
            })),
        )
    })??;
    Ok(Json(result))
}

fn run_check(
    state: Arc<AppState>,
    params: crate::request::CheckParams,
    text: String,
    auto_requested: bool,
    fallback_language: Language,
) -> Result<CheckResult, (StatusCode, Json<serde_json::Value>)> {
    let (language, detected) = if auto_requested {
        match detect_language(&text) {
            Some((lang, confidence)) => (lang.clone(), Some((lang, confidence))),
            None => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "error": "Language detection failed for 'auto'; specify an explicit 'language' parameter"
                    })),
                ));
            }
        }
    } else {
        (fallback_language, None)
    };

    let engine = if let Some(e) = state.engine_for(language.code()) {
        e
    } else if let Some(e) = state.engine_for(language.short_code()) {
        e
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("Unsupported language: {}", language.code())
            })),
        ));
    };

    let mut request = CheckRequest::new(text, language);
    request.enabled_rules = params.get_enabled_rules();
    request.disabled_rules = params.get_disabled_rules();
    request.enabled_categories = params.get_enabled_categories();
    request.disabled_categories = params.get_disabled_categories();
    request.level = params.level.clone();
    request.picky = params.picky;
    request.mother_tongue = params
        .mother_tongue
        .as_deref()
        .and_then(Language::from_code);
    request.user_words = state
        .user_words
        .read()
        .expect("user words lock poisoned")
        .iter()
        .cloned()
        .collect();

    let mut result = engine.check_with_request(&request);
    if let Some((lang, confidence)) = detected {
        result.language.detected.code = lang.code().to_string();
        result.language.detected.name = lang.name().to_string();
        result.language.detected.confidence = confidence;
    }
    Ok(result)
}

fn detect_language(text: &str) -> Option<(Language, f64)> {
    let detector = og_langs::detection::LanguageDetector::shared()?;
    let mut supported: Vec<String> = crate::server::ENGINE_CODES
        .iter()
        .filter_map(|code| Language::from_code(code).map(|lang| lang.short_code().to_string()))
        .collect();
    supported.sort_unstable();
    supported.dedup();
    let supported_refs: Vec<&str> = supported.iter().map(String::as_str).collect();
    let (code, confidence) = detector.detect(text, &supported_refs)?;
    Language::from_code(&code).map(|lang| (lang, confidence))
}

pub async fn handle_languages(State(state): State<Arc<AppState>>) -> Json<Vec<LanguagesResponse>> {
    let languages = state
        .language_codes()
        .into_iter()
        .filter_map(|code| {
            Language::from_code(code).map(|l| LanguagesResponse {
                name: l.name().to_string(),
                code: l.short_code().to_string(),
                long_code: l.code().to_string(),
            })
        })
        .collect();
    Json(languages)
}

pub async fn handle_version() -> Json<VersionResponse> {
    Json(VersionResponse {
        name: "OpenGrammar".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        api_version: 2,
    })
}

pub async fn handle_info() -> Json<InfoResponse> {
    Json(InfoResponse {
        name: "OpenGrammar".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        api_version: 2,
        max_text_length: MAX_TEXT_LENGTH,
        premium: false,
    })
}

pub async fn handle_max_text_length() -> Json<MaxTextLengthResponse> {
    Json(MaxTextLengthResponse {
        max_text_length: MAX_TEXT_LENGTH,
    })
}

pub async fn handle_config_info(
    State(state): State<Arc<AppState>>,
    Query(params): Query<ConfigInfoParams>,
) -> Result<Json<ConfigInfoResponse>, ApiError> {
    let code = params
        .language
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "'language' parameter missing"))?
        .to_string();
    let language = Language::from_code(&code).ok_or_else(|| {
        api_error(
            StatusCode::BAD_REQUEST,
            format!("Unsupported language: {code}"),
        )
    })?;
    let full_code = language.code().to_string();
    let short_code = language.short_code().to_string();
    let unsupported_code = language.code().to_string();
    let result = tokio::task::spawn_blocking(move || {
        let engine = state
            .engine_for(&full_code)
            .or_else(|| state.engine_for(&short_code))?;
        let software = og_core::SoftwareInfo::default();
        Some(ConfigInfoResponse {
            software: ConfigInfoSoftware {
                name: software.name,
                version: software.version,
                build_date: software.build_date,
                premium: false,
            },
            parameter: ConfigInfoParameter {
                max_text_length: MAX_TEXT_LENGTH,
            },
            rules: engine
                .rule_infos()
                .into_iter()
                .map(|info| ConfigInfoRule {
                    rule_id: info.id,
                    description: info.description,
                    is_dictionary_based_spelling_rule: info
                        .is_dictionary_based_spelling
                        .then(|| "yes".to_string()),
                    is_default_off: (!info.is_default_on).then(|| "yes".to_string()),
                    category_id: info.category_id,
                    category_name: info.category_name,
                    loc_quality_issue_type: info.issue_type,
                    is_text_level_rule: info.is_text_level.then(|| "yes".to_string()),
                })
                .collect(),
        })
    })
    .await
    .map_err(|err| {
        tracing::error!("configinfo task join error: {err}");
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Config info execution failed",
        )
    })?;
    match result {
        Some(response) => Ok(Json(response)),
        None => Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("Unsupported language: {unsupported_code}"),
        )),
    }
}

fn merged_word_params(
    query: WordParams,
    form: Result<Form<WordParams>, FormRejection>,
) -> WordParams {
    match form {
        Ok(Form(body)) => query.or(body),
        Err(_) => query,
    }
}

fn requested_words(params: &WordParams) -> Result<Vec<String>, ApiError> {
    if params.is_batch() {
        let words = params.batch_words();
        if words.is_empty() {
            return Err(api_error(
                StatusCode::BAD_REQUEST,
                "Missing 'word' parameter",
            ));
        }
        return Ok(words);
    }
    params
        .get_word()
        .map(|word| vec![word])
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "Missing 'word' parameter"))
}

pub async fn handle_words_list(
    State(state): State<Arc<AppState>>,
    Query(params): Query<WordParams>,
) -> Result<Json<WordsResponse>, ApiError> {
    if params.dict.is_some() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Use parameter 'dicts', not 'dict' in GET /words API method.",
        ));
    }
    let all: Vec<String> = state
        .user_words
        .read()
        .expect("user words lock poisoned")
        .iter()
        .cloned()
        .collect();
    let offset = params.offset.unwrap_or(0).min(all.len());
    let limit = params.limit.unwrap_or(10);
    let end = offset.saturating_add(limit).min(all.len());
    Ok(Json(WordsResponse {
        words: all[offset..end].to_vec(),
        offset,
        limit,
    }))
}

pub async fn handle_words_add(
    State(state): State<Arc<AppState>>,
    Query(query): Query<WordParams>,
    form: Result<Form<WordParams>, FormRejection>,
) -> Result<Json<WordMutationResponse>, ApiError> {
    let params = merged_word_params(query, form);
    let words = requested_words(&params)?;
    let mut any_new = false;
    {
        let mut store = state.user_words.write().expect("user words lock poisoned");
        for word in &words {
            if store.insert(word.clone()) {
                any_new = true;
            }
        }
    }
    Ok(Json(WordMutationResponse {
        status: if any_new { "added" } else { "exists" }.to_string(),
        word: words.join(" "),
    }))
}

pub async fn handle_words_add_java(
    State(state): State<Arc<AppState>>,
    Query(query): Query<WordParams>,
    form: Result<Form<WordParams>, FormRejection>,
) -> Result<Json<WordAddedResponse>, ApiError> {
    let params = merged_word_params(query, form);
    let batch = params.is_batch();
    let words = requested_words(&params)?;
    let mut any_new = false;
    {
        let mut store = state.user_words.write().expect("user words lock poisoned");
        for word in &words {
            if store.insert(word.clone()) {
                any_new = true;
            }
        }
    }
    Ok(Json(WordAddedResponse {
        added: batch || any_new,
    }))
}

pub async fn handle_words_remove(
    State(state): State<Arc<AppState>>,
    Query(params): Query<WordParams>,
) -> Result<Json<WordMutationResponse>, ApiError> {
    let words = requested_words(&params)?;
    let mut any_removed = false;
    {
        let mut store = state.user_words.write().expect("user words lock poisoned");
        for word in &words {
            if store.remove(word) {
                any_removed = true;
            }
        }
    }
    if !any_removed {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            format!("Word not found: {}", words.join(" ")),
        ));
    }
    Ok(Json(WordMutationResponse {
        status: "deleted".to_string(),
        word: words.join(" "),
    }))
}

pub async fn handle_words_delete_java(
    State(state): State<Arc<AppState>>,
    Query(query): Query<WordParams>,
    form: Result<Form<WordParams>, FormRejection>,
) -> Result<Json<WordDeletedResponse>, ApiError> {
    let params = merged_word_params(query, form);
    let words = requested_words(&params)?;
    let mut any_removed = false;
    {
        let mut store = state.user_words.write().expect("user words lock poisoned");
        for word in &words {
            if store.remove(word) {
                any_removed = true;
            }
        }
    }
    Ok(Json(WordDeletedResponse {
        deleted: any_removed,
    }))
}

pub async fn handle_users_me() -> Json<UserInfoResponse> {
    Json(UserInfoResponse {
        id: 0,
        first_name: "Anonymous".to_string(),
        last_name: "User".to_string(),
        email: None,
        is_premium: false,
        is_anonymous: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::build_app;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tower::ServiceExt;

    fn app() -> axum::Router {
        build_app(Arc::new(AppState::new()))
    }

    async fn send(request: axum::http::Request<Body>) -> (axum::http::StatusCode, Value) {
        let response = app().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn get(uri: &str) -> (axum::http::StatusCode, Value) {
        send(
            axum::http::Request::builder()
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    async fn send_to(
        app: &axum::Router,
        request: axum::http::Request<Body>,
    ) -> (axum::http::StatusCode, Value) {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn get_to(app: &axum::Router, uri: &str) -> (axum::http::StatusCode, Value) {
        send_to(
            app,
            axum::http::Request::builder()
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    fn percent_encode(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(byte as char)
                }
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }

    fn shared_app() -> (Arc<AppState>, axum::Router) {
        let state = Arc::new(AppState::new());
        let app = build_app(Arc::clone(&state));
        (state, app)
    }

    #[tokio::test]
    async fn check_without_text_is_a_json_bad_request() {
        for uri in [
            "/v2/check?language=en-US",
            "/v2/check?language=en-US&text=",
            "/v2/check",
        ] {
            let (status, json) = get(uri).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert_eq!(json["error"], "Missing 'text' parameter", "{uri}: {json}");
        }
    }

    #[tokio::test]
    async fn check_with_unknown_or_absent_language_is_rejected() {
        for uri in ["/v2/check?text=Hello&language=xx", "/v2/check?text=Hello"] {
            let (status, json) = get(uri).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert_eq!(
                json["error"], "Missing or invalid 'language' parameter",
                "{uri}: {json}"
            );
        }
    }

    #[tokio::test]
    async fn check_reads_data_as_text_before_validating_language() {
        let (status, json) = get("/v2/check?language=xx&data=Hello").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            json["error"], "Missing or invalid 'language' parameter",
            "data must satisfy the text requirement so only the language error remains: {json}"
        );
    }

    #[tokio::test]
    async fn check_rejects_text_over_the_length_cap() {
        let body = format!("language=en-US&text={}", "x".repeat(MAX_TEXT_LENGTH + 1));
        let (status, json) = send(
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/check")
                .body(Body::from(body))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            json["error"],
            format!("Text is too long. Maximum length is {MAX_TEXT_LENGTH} characters.")
        );
    }

    #[tokio::test]
    async fn check_auto_fails_when_detection_cannot_identify_a_language() {
        let text = percent_encode("!!! ??? ...");
        let (status, json) = get(&format!("/v2/check?language=auto&text={text}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            json["error"],
            "Language detection failed for 'auto'; specify an explicit 'language' parameter"
        );
    }

    #[tokio::test]
    async fn version_endpoint_reports_the_api_contract() {
        let (status, json) = get("/v2/version").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["name"], "OpenGrammar");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["apiVersion"], 2);
    }

    #[tokio::test]
    async fn info_endpoint_reports_name_version_and_limits() {
        let (status, json) = get("/v2/info").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["name"], "OpenGrammar");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["apiVersion"], 2);
        assert_eq!(json["maxTextLength"], MAX_TEXT_LENGTH);
        assert_eq!(json["premium"], false);
    }

    #[tokio::test]
    async fn max_text_length_endpoint_exposes_the_cap() {
        let (status, json) = get("/v2/maxtextlength").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["maxTextLength"], MAX_TEXT_LENGTH);
    }

    #[tokio::test]
    async fn languages_endpoint_lists_sorted_advertised_engines() {
        let (status, json) = get("/v2/languages").await;
        assert_eq!(status, StatusCode::OK);
        let languages = json.as_array().expect("array body");
        assert_eq!(languages.len(), crate::server::ENGINE_CODES.len());
        let mut expected: Vec<&str> = crate::server::ENGINE_CODES.to_vec();
        expected.sort_unstable();
        let expected: Vec<String> = expected
            .iter()
            .map(|code| {
                Language::from_code(code)
                    .map(|l| l.code().to_string())
                    .unwrap_or_default()
            })
            .collect();
        let long_codes: Vec<String> = languages
            .iter()
            .map(|l| l["longCode"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(long_codes, expected);
        for language in languages {
            assert!(language["name"].as_str().is_some_and(|n| !n.is_empty()));
            assert!(language["code"].as_str().is_some_and(|c| !c.is_empty()));
        }
    }

    #[tokio::test]
    async fn config_info_requires_language_and_rejects_unknown() {
        let (status, json) = get("/v2/configinfo").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "'language' parameter missing");
        let (status, json) = get("/v2/configinfo?language=xx").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Unsupported language: xx");
    }

    #[tokio::test]
    async fn config_info_en_returns_java_shape() {
        let (status, json) = get("/v2/configinfo?language=en").await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["software"]["name"], "OpenGrammar");
        assert_eq!(json["software"]["premium"], false);
        assert!(json["software"]["version"].is_string());
        assert!(json["software"]["buildDate"].is_string());
        assert_eq!(json["parameter"]["maxTextLength"], MAX_TEXT_LENGTH);
        let rules = json["rules"].as_array().expect("rules array");
        for rule in rules {
            assert!(rule["ruleId"].is_string());
            assert!(rule.get("minToCheckParagraph").is_none());
            if let Some(value) = rule.get("isDictionaryBasedSpellingRule") {
                assert_eq!(value, "yes");
            }
            if let Some(value) = rule.get("isTextLevelRule") {
                assert_eq!(value, "yes");
            }
        }
    }

    #[tokio::test]
    async fn users_me_reports_anonymous_stub() {
        let (status, json) = get("/v2/users/me").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["id"], 0);
        assert_eq!(json["firstName"], "Anonymous");
        assert_eq!(json["lastName"], "User");
        assert!(json["email"].is_null());
        assert_eq!(json["isPremium"], false);
        assert_eq!(json["isAnonymous"], true);
    }

    #[tokio::test]
    async fn words_lifecycle_over_fork_routes() {
        let (_state, app) = shared_app();
        let (status, json) = get_to(&app, "/v2/words").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["words"], serde_json::json!([]));
        assert_eq!(json["limit"], 10);

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("word=hello"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "added");
        assert_eq!(json["word"], "hello");

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words?word=hello")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "exists");

        let (_, json) = get_to(&app, "/v2/words").await;
        assert_eq!(json["words"], serde_json::json!(["hello"]));

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::DELETE)
                .uri("/v2/words?word=hello")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "deleted");

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::DELETE)
                .uri("/v2/words?word=hello")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["error"], "Word not found: hello");

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::DELETE)
                .uri("/v2/words")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Missing 'word' parameter");

        let (status, _) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn words_pagination_and_default_limit() {
        let (_state, app) = shared_app();
        for index in 0..12 {
            let word = format!("w{index:02}");
            let (status, _) = send_to(
                &app,
                axum::http::Request::builder()
                    .method(axum::http::Method::POST)
                    .uri(format!("/v2/words?word={word}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        }
        let (_, json) = get_to(&app, "/v2/words").await;
        assert_eq!(json["words"].as_array().unwrap().len(), 10);
        assert_eq!(json["limit"], 10);
        assert_eq!(json["offset"], 0);
        let (_, json) = get_to(&app, "/v2/words?offset=10&limit=10").await;
        assert_eq!(json["words"], serde_json::json!(["w10", "w11"]));
        let (_, json) = get_to(&app, "/v2/words?offset=1&limit=1").await;
        assert_eq!(json["words"], serde_json::json!(["w01"]));
        assert_eq!(json["offset"], 1);
        assert_eq!(json["limit"], 1);
    }

    #[tokio::test]
    async fn words_java_add_and_delete_routes() {
        let (_state, app) = shared_app();
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/add?word=alpha")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["added"], true);
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/add?word=alpha")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["added"], false);

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/delete?word=alpha")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["deleted"], true);
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/delete?word=alpha")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["deleted"], false);

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/add")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "Missing 'word' parameter");
    }

    #[tokio::test]
    async fn words_batch_mode_adds_and_deletes_via_query_and_form() {
        let (_state, app) = shared_app();
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/add?mode=batch&words=alpha+beta+gamma")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["added"], true);
        let (_, json) = get_to(&app, "/v2/words?limit=10").await;
        assert_eq!(json["words"], serde_json::json!(["alpha", "beta", "gamma"]));

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/delete")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("mode=batch&words=alpha+beta"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["deleted"], true);
        let (_, json) = get_to(&app, "/v2/words").await;
        assert_eq!(json["words"], serde_json::json!(["gamma"]));

        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words?mode=batch&words=delta+epsilon")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["status"], "added");
        let (_, json) = get_to(&app, "/v2/words").await;
        assert_eq!(
            json["words"],
            serde_json::json!(["delta", "epsilon", "gamma"])
        );
    }

    #[tokio::test]
    async fn words_batch_delete_non_existent_returns_deleted_false() {
        let (_state, app) = shared_app();
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words/delete?mode=batch&words=alpha+beta")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json, serde_json::json!({"deleted": false}));
    }

    #[tokio::test]
    async fn words_get_rejects_dict_parameter_with_java_error() {
        let (_state, app) = shared_app();
        let (status, json) = get_to(&app, "/v2/words?dict=en").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            json["error"],
            "Use parameter 'dicts', not 'dict' in GET /words API method."
        );
        let (status, _) = get_to(&app, "/v2/words?dicts=en").await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn auto_detection_handles_french_spanish_and_portuguese() {
        if og_langs::engine::find_lt_resource_dir().is_none()
            || og_langs::detection::LanguageDetector::shared().is_none()
        {
            eprintln!("skipping auto-detection: LT resources unavailable");
            return;
        }
        let cases = [
            (
                "fr",
                "Bonjour, ceci est une phrase française assez longue pour être détectée correctement par le système, merci beaucoup.",
            ),
            (
                "es",
                "Hola, esta es una frase en español suficientemente larga para ser detectada correctamente por el sistema, muchas gracias.",
            ),
            (
                "pt",
                "Olá, esta é uma frase em português longa o suficiente para ser detectada corretamente pelo sistema, muito obrigado.",
            ),
        ];
        for (expected, text) in cases {
            let uri = format!("/v2/check?language=auto&text={}", percent_encode(text));
            let (status, json) = get(&uri).await;
            assert_eq!(status, StatusCode::OK, "{expected}: {json}");
            assert_eq!(
                json["language"]["detectedLanguage"]["code"], expected,
                "{json}"
            );
        }
    }

    #[tokio::test]
    async fn check_reports_extended_sentence_ranges_for_two_sentences() {
        let text = "Bonjour le monde. Merci beaucoup.";
        let uri = format!("/v2/check?language=fr&text={}", percent_encode(text));
        let (status, json) = get(&uri).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let ranges = json["extendedSentenceRanges"].as_array().expect("ranges");
        assert_eq!(ranges.len(), 2, "{json}");
        assert_eq!(ranges[0]["from"], 0);
        assert_eq!(ranges[0]["detectedLanguages"][0]["language"], "fr");
        assert_eq!(ranges[0]["detectedLanguages"][0]["rate"], 1.0);
        assert!(ranges[1]["from"].as_u64().unwrap() > ranges[0]["from"].as_u64().unwrap());
    }

    #[tokio::test]
    async fn user_word_suppresses_spelling_match_end_to_end() {
        if og_langs::engine::find_lt_resource_dir().is_none() {
            eprintln!("skipping user-word suppression: LT resources unavailable");
            return;
        }
        let (_state, app) = shared_app();
        let uri = "/v2/check?language=en-US&text=teh+house";
        let (status, baseline) = get_to(&app, uri).await;
        assert_eq!(status, StatusCode::OK, "{baseline}");
        let spelling_ids = |json: &Value| -> Vec<String> {
            json["matches"]
                .as_array()
                .map(|matches| {
                    matches
                        .iter()
                        .filter(|m| {
                            let id = m["rule"]["id"].as_str().unwrap_or_default();
                            id == "SPELLING_RULE"
                                || id.starts_with("MORFOLOGIK_RULE")
                                || id.ends_with("_SPELLING_RULE")
                        })
                        .map(|m| m["rule"]["id"].as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        if spelling_ids(&baseline).is_empty() {
            eprintln!("skipping user-word suppression: baseline has no spelling match: {baseline}");
            return;
        }
        let (status, json) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/v2/words?word=teh")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{json}");

        let (status, suppressed) = get_to(&app, uri).await;
        assert_eq!(status, StatusCode::OK, "{suppressed}");
        assert!(
            spelling_ids(&suppressed).is_empty(),
            "spelling match for teh must be suppressed: {suppressed}"
        );

        let (status, _) = send_to(
            &app,
            axum::http::Request::builder()
                .method(axum::http::Method::DELETE)
                .uri("/v2/words?word=teh")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, restored) = get_to(&app, uri).await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert!(!spelling_ids(&restored).is_empty(), "{restored}");
    }

    #[tokio::test]
    async fn cors_preflight_is_answered_by_the_permissive_layer() {
        let response = app()
            .oneshot(
                axum::http::Request::builder()
                    .method(axum::http::Method::OPTIONS)
                    .uri("/v2/languages")
                    .header("origin", "https://example.org")
                    .header("access-control-request-method", "GET")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .contains_key("access-control-allow-origin")
        );
    }
}
