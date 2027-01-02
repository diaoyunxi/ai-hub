use crate::config::{Config, LimitRule, Provider};
use crate::state::{AppState, Phase, FALLBACK_COOLDOWN_SECS};
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- 通用返回

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn bad(msg: impl Into<String>) -> ApiError { ApiError(StatusCode::BAD_REQUEST, msg.into()) }
fn not_found(msg: impl Into<String>) -> ApiError { ApiError(StatusCode::NOT_FOUND, msg.into()) }
fn upstream_err(msg: impl Into<String>) -> ApiError { ApiError(StatusCode::BAD_GATEWAY, msg.into()) }

fn ok_json(v: Value) -> Response { Json(v).into_response() }

// ---------------------------------------------------------------- 管理接口 DTO

fn input_true() -> bool { true }
fn input_timeout() -> u64 { 120 }
fn input_color() -> String { "#6c8cff".into() }

#[derive(Debug, Deserialize)]
pub struct ProviderInput {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub display_name: String,
    #[serde(default)] pub base_url: String,
    #[serde(default)] pub api_key: String,
    #[serde(default)] pub models: Vec<String>,
    #[serde(default = "input_true")] pub enabled: bool,
    #[serde(default = "input_color")] pub color: String,
    #[serde(default = "input_timeout")] pub timeout_secs: u64,
    #[serde(default)] pub limit: Option<LimitRule>,
    #[serde(default)] pub model_limits: HashMap<String, LimitRule>,
}

#[derive(Serialize)]
struct ProviderView {
    #[serde(flatten)] provider: Provider,
    aliases: Vec<String>,
    key_hint: String,
    model_count: usize,
    limit_summary: String,
}

fn view(p: &Provider) -> ProviderView {
    let aliases = p.models.iter().map(|m| p.alias(m)).collect();
    let key_hint = if p.api_key.is_empty() {
        String::new()
    } else {
        let tail: String = p.api_key.chars().rev().take(4).collect::<String>().chars().rev().collect();
        format!("••••••••{}", tail)
    };
    let limit_summary = p.limit.as_ref().map(|r| r.summary()).unwrap_or_else(|| "未配置".into());
    ProviderView { provider: p.clone(), aliases, key_hint, model_count: p.models.len(), limit_summary }
}

fn validate(i: &ProviderInput) -> ApiResult<()> {
    if !Provider::valid_name(&i.name) {
        return Err(bad("前缀名不能为空，且不能包含 / @ 或空白字符"));
    }
    if i.base_url.trim().is_empty() || !(i.base_url.starts_with("http://") || i.base_url.starts_with("https://")) {
        return Err(bad("Base URL 必须是 http(s):// 开头的完整地址"));
    }
    // 模型允许为空：由「从上游获取模型」勾选加入，可先保存 0 个模型
    if i.models.iter().any(|m| m.trim().is_empty()) {
        return Err(bad("模型名不能为空"));
    }
    if i.timeout_secs == 0 || i.timeout_secs > 3600 {
        return Err(bad("超时时间需在 1~3600 秒之间"));
    }
    let rules = i.limit.iter().chain(i.model_limits.values());
    for r in rules {
        if !r.valid() { return Err(bad("限流窗口需 1~86400 秒、上限需 1~1000000")); }
        if !r.is_time() { return Err(bad("目前仅支持时间窗口类限流规则")); }
        if !["sliding", "fixed"].contains(&r.window_kind.as_str()) { return Err(bad("窗口类型仅支持 sliding / fixed")); }
        if !["requests", "tokens"].contains(&r.metric.as_str()) { return Err(bad("计量维度仅支持 requests / tokens")); }
    }
    Ok(())
}

fn to_provider(i: ProviderInput, id: String) -> Provider {
    Provider {
        id,
        name: i.name.trim().to_string(),
        display_name: i.display_name.trim().to_string(),
        base_url: i.base_url.trim().to_string(),
        api_key: i.api_key.trim().to_string(),
        models: i.models.iter().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
        enabled: i.enabled,
        protocol: "openai".into(),
        color: if i.color.trim().is_empty() { input_color() } else { i.color.trim().to_string() },
        timeout_secs: i.timeout_secs,
        limit: i.limit.filter(|r| r.valid() && r.is_time() && r.enabled),
        model_limits: i.model_limits.into_iter()
            .filter(|(k, r)| !k.trim().is_empty() && i.models.iter().any(|m| m.trim() == k.trim()) && r.valid() && r.is_time() && r.enabled)
            .collect(),
    }
}

pub async fn health() -> Response { ok_json(json!({ "status": "ok" })) }

pub async fn list_providers(State(st): State<AppState>) -> Response {
    let cfg = st.config.read().await;
    ok_json(json!({ "data": cfg.providers.iter().map(view).collect::<Vec<_>>() }))
}

pub async fn create_provider(State(st): State<AppState>, Json(i): Json<ProviderInput>) -> ApiResult<Response> {
    validate(&i)?;
    let mut cfg = st.config.write().await;
    if cfg.providers.iter().any(|p| p.name == i.name.trim()) {
        return Err(bad("该前缀名已存在，模型别名会冲突"));
    }
    let id = if i.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()[..8].to_string()
    } else { i.id.trim().to_string() };
    if cfg.find(&id).is_some() { return Err(bad("ID 已存在")); }
    let p = to_provider(i, id);
    cfg.providers.push(p.clone());
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "data": view(&p) })))
}

pub async fn update_provider(
    State(st): State<AppState>, Path(id): Path<String>, Json(i): Json<ProviderInput>,
) -> ApiResult<Response> {
    validate(&i)?;
    let mut cfg = st.config.write().await;
    let old = cfg.find(&id).cloned().ok_or_else(|| not_found("提供商不存在"))?;
    if cfg.providers.iter().any(|p| p.name == i.name.trim() && p.id != id) {
        return Err(bad("该前缀名已被其他提供商使用"));
    }
    // UI 不回显真实密钥：留空或掩码时保持原值
    let key = if i.api_key.trim().is_empty() || i.api_key.starts_with('•') { old.api_key.clone() } else { i.api_key.trim().to_string() };
    let mut p = to_provider(i, id.clone());
    p.api_key = key;
    p.protocol = old.protocol;
    *cfg.providers.iter_mut().find(|p| p.id == id).unwrap() = p.clone();
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "data": view(&p) })))
}

pub async fn delete_provider(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let mut cfg = st.config.write().await;
    let before = cfg.providers.len();
    cfg.providers.retain(|p| p.id != id);
    if cfg.providers.len() == before { return Err(not_found("提供商不存在")); }
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "deleted": id })))
}

pub async fn toggle_provider(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let mut cfg = st.config.write().await;
    let p = cfg.providers.iter_mut().find(|p| p.id == id).ok_or_else(|| not_found("提供商不存在"))?;
    p.enabled = !p.enabled;
    let v = view(p);
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "data": v })))
}

#[derive(Deserialize)]
pub struct BulkInput { ids: Vec<String>, action: String }

pub async fn bulk_providers(State(st): State<AppState>, Json(b): Json<BulkInput>) -> ApiResult<Response> {
    let mut cfg = st.config.write().await;
    match b.action.as_str() {
        "delete" => cfg.providers.retain(|p| !b.ids.contains(&p.id)),
        "enable" => cfg.providers.iter_mut().filter(|p| b.ids.contains(&p.id)).for_each(|p| p.enabled = true),
        "disable" => cfg.providers.iter_mut().filter(|p| b.ids.contains(&p.id)).for_each(|p| p.enabled = false),
        _ => return Err(bad("不支持的批量操作")),
    }
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "updated": b.ids.len() })))
}

#[derive(Deserialize)]
pub struct ReorderInput { ids: Vec<String> }

/// 拖拽排序后持久化顺序
pub async fn reorder_providers(State(st): State<AppState>, Json(r): Json<ReorderInput>) -> ApiResult<Response> {
    let mut cfg = st.config.write().await;
    let mut sorted = Vec::with_capacity(cfg.providers.len());
    for id in &r.ids {
        if let Some(p) = cfg.providers.iter().find(|p| &p.id == id).cloned() { sorted.push(p); }
    }
    for p in &cfg.providers { if !r.ids.contains(&p.id) { sorted.push(p.clone()); } }
    cfg.providers = sorted;
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "data": cfg.providers.iter().map(view).collect::<Vec<_>>() })))
}

// ---------------------------------------------------------------- 上游模型拉取

/// 兼容 OpenAI 标准 data[].id，以及多种常见返回格式
fn extract_models(v: &Value) -> Vec<String> {
    let arr: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => {
            let mut a = Vec::new();
            for k in ["data", "models", "items", "result"] {
                if let Some(Value::Array(x)) = o.get(k) { a.extend(x.iter()); }
            }
            a
        }
        _ => Vec::new(),
    };
    let mut out: Vec<String> = arr.into_iter().filter_map(|x| match x {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Object(o) => {
            for k in ["id", "name", "model", "model_name", "model_id"] {
                if let Some(Value::String(s)) = o.get(k) {
                    if !s.trim().is_empty() { return Some(s.trim().to_string()); }
                }
            }
            None
        }
        _ => None,
    }).collect();
    out.sort();
    out.dedup();
    out
}

async fn fetch_upstream_models(st: &AppState, base_url: &str, api_key: &str) -> ApiResult<Vec<String>> {
    let base = base_url.trim().trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(bad("Base URL 必须是 http(s):// 开头的完整地址"));
    }
    let url = format!("{}/models", base);
    let mut req = st.client.get(&url).timeout(Duration::from_secs(15));
    if !api_key.trim().is_empty() { req = req.bearer_auth(api_key.trim()); }
    let resp = req.send().await.map_err(|e| upstream_err(format!("连接上游失败: {}", e)))?;
    let status = resp.status();
    let bytes = resp.bytes().await.map_err(|e| upstream_err(format!("读取上游响应失败: {}", e)))?;
    if !status.is_success() {
        return Err(upstream_err(format!("上游 /models 返回 HTTP {}：{}",
            status.as_u16(), String::from_utf8_lossy(&bytes).chars().take(160).collect::<String>())));
    }
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|_| upstream_err("上游 /models 返回内容不是合法 JSON"))?;
    Ok(extract_models(&v))
}

#[derive(Debug, Deserialize)]
pub struct FetchModelsInput {
    #[serde(default)] pub base_url: String,
    #[serde(default)] pub api_key: String,
}

/// POST /api/providers/fetch-models —— 临时凭据拉取，不写回配置（新增时凭据尚未落盘）
pub async fn fetch_models(State(st): State<AppState>, Json(i): Json<FetchModelsInput>) -> ApiResult<Response> {
    let models = fetch_upstream_models(&st, &i.base_url, &i.api_key).await?;
    Ok(ok_json(json!({ "data": models, "count": models.len() })))
}

/// GET /api/providers/:id/models —— 用已保存的凭据拉取（编辑 / 刷新）
pub async fn provider_models(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let p = st.config.read().await.find(&id).cloned().ok_or_else(|| not_found("提供商不存在"))?;
    let models = fetch_upstream_models(&st, p.base(), &p.api_key).await?;
    Ok(ok_json(json!({ "data": models, "count": models.len() })))
}

pub async fn test_provider(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let p = st.config.read().await.find(&id).cloned().ok_or_else(|| not_found("提供商不存在"))?;
    let started = Instant::now();
    let url = format!("{}/models", p.base());
    let res = st.client.get(&url).bearer_auth(&p.api_key)
        .timeout(Duration::from_secs(15)).send().await;
    let (ok, status, msg) = match res {
        Ok(r) => {
            let s = r.status();
            (s.is_success(), s.as_u16(), if s.is_success() { "连接成功".to_string() } else { format!("上游返回 HTTP {}", s.as_u16()) })
        }
        Err(e) => (false, 0, format!("连接失败: {}", e)),
    };
    Ok(ok_json(json!({ "ok": ok, "status": status, "latency_ms": started.elapsed().as_millis(), "message": msg })))
}

pub async fn stats(State(st): State<AppState>) -> Response {
    ok_json(serde_json::to_value(st.stats().await).unwrap_or(json!({})))
}

pub async fn activity(State(st): State<AppState>) -> Response {
    ok_json(json!({ "data": st.activities(50).await }))
}

/// GET /api/requests/active —— 正在处理的请求与各阶段历史平均耗时
pub async fn active_requests(State(st): State<AppState>) -> Response {
    let (views, avg) = st.active_snapshot().await;
    ok_json(json!({
        "data": views,
        "avg_ms": {
            "gateway": avg[0], "upstream": avg[1], "response": avg[2], "writeback": avg[3]
        }
    }))
}

// ---------------------------------------------------------------- OpenAI 兼容接口

/// GET /v1/models —— 聚合所有启用提供商的模型
pub async fn list_models(State(st): State<AppState>) -> Response {
    let cfg = st.config.read().await;
    let created = chrono::Utc::now().timestamp();
    let mut data: Vec<Value> = cfg.aliases().into_iter().map(|(alias, p)| {
        let origin = alias.strip_prefix('@').and_then(|s| s.split_once('/')).map(|x| x.1).unwrap_or("");
        json!({
            "id": alias,
            "object": "model",
            "created": created,
            "owned_by": p.name,
            "provider": p.label(),
            "origin_model": origin
        })
    }).collect();
    if cfg.auto.enabled && !cfg.auto_chain().is_empty() {
        data.push(json!({
            "id": "auto", "object": "model", "created": created,
            "owned_by": "ai-hub", "provider": "Auto 顺序链",
            "origin_model": cfg.auto_chain().join(" → ")
        }));
    }
    ok_json(json!({ "object": "list", "data": data }))
}

/// 一次上游尝试的结果分类
struct AttemptErr {
    status: u16,
    reason: String,
    retryable: bool,
    bytes: Vec<u8>,
}

/// 向单个提供商发一次 chat/completions；可重试错误（429 / 5xx / 超时 / 网络）带 retryable 标记
async fn attempt(st: &AppState, provider: &Provider, body: &Value) -> Result<reqwest::Response, AttemptErr> {
    let url = format!("{}/chat/completions", provider.base());
    let send = st.client.post(&url)
        .bearer_auth(&provider.api_key)
        .timeout(Duration::from_secs(provider.timeout_secs))
        .json(body)
        .send().await;
    let resp = match send {
        Ok(r) => r,
        Err(e) => return Err(AttemptErr {
            status: 502, reason: format!("上游请求失败: {}", e), retryable: true, bytes: Vec::new(),
        }),
    };
    let status = resp.status().as_u16();
    if resp.status().is_success() { return Ok(resp); }
    let bytes = resp.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
    let retryable = status == 429 || status >= 500;
    let reason = if status == 429 { "上游限流 429".into() }
        else if status >= 500 { format!("上游故障 HTTP {}", status) }
        else { format!("上游返回 HTTP {}", status) };
    Err(AttemptErr { status, reason, retryable, bytes })
}

/// 某别名实际生效的限流规则（模型级覆盖优先）
fn effective_limit(cfg: &Config, alias: &str) -> Option<LimitRule> {
    let (p, origin) = cfg.resolve(alias)?;
    p.limit_of(&origin).cloned()
}

/// 冷却时长：取限流规则窗口；未配置规则时用内置兜底
fn cooldown_for(rule: Option<&LimitRule>) -> u64 {
    rule.filter(|r| r.active()).map(|r| r.window_secs).unwrap_or(FALLBACK_COOLDOWN_SECS)
}

fn local_429(msg: &str) -> Response {
    (StatusCode::TOO_MANY_REQUESTS, Json(json!({
        "error": { "message": msg, "type": "rate_limit_error" }
    }))).into_response()
}

/// 把一次成功的上游响应转成对外响应（含 SSE 改写、阶段推进与统计）
async fn forward_response(
    st: &AppState, resp: reqwest::Response, out_model: &str, limit_alias: Option<&str>, req_id: &str,
    provider_name: &str, started: Instant, stream: bool,
) -> ApiResult<Response> {
    let status = resp.status();
    let code = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    st.set_phase(req_id, Phase::Response).await;

    if stream && status.is_success() {
        if let Some(a) = limit_alias { st.limit_settle_tokens(a, 0).await; }
        let body_stream = patched_stream(resp.bytes_stream(), out_model.to_string(), st.clone(), req_id.to_string());
        st.record(provider_name, out_model, status.as_u16(), true, started.elapsed().as_millis() as u64, true).await;
        return Ok(Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .header(header::CONNECTION, "keep-alive")
            .body(Body::from_stream(body_stream))
            .unwrap());
    }

    let bytes = resp.bytes().await.map_err(|e| {
        let st2 = st.clone(); let rid = req_id.to_string();
        tokio::spawn(async move { st2.fail_request(&rid).await; });
        upstream_err(format!("读取上游响应失败: {}", e))
    })?;
    let mut v: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({
        "error": { "message": "上游返回非 JSON 内容", "raw": String::from_utf8_lossy(&bytes).chars().take(500).collect::<String>() }
    }));
    if let Some(a) = limit_alias {
        let tokens = v.get("usage").and_then(|u| u.get("total_tokens")).and_then(Value::as_u64).unwrap_or(0);
        st.limit_settle_tokens(a, tokens).await;
    }
    if v.is_object() { v["model"] = json!(out_model); }
    st.set_phase(req_id, Phase::Writeback).await;
    st.record(provider_name, out_model, status.as_u16(), status.is_success(), started.elapsed().as_millis() as u64, stream).await;
    if status.is_success() { st.finish_request(req_id).await; } else { st.fail_request(req_id).await; }
    Ok((code, Json(v)).into_response())
}

fn error_body(bytes: &[u8], fallback: &str) -> Value {
    serde_json::from_slice::<Value>(bytes).unwrap_or_else(|_| json!({ "error": { "message": fallback } }))
}

/// POST /v1/chat/completions —— 解析 @provider/ 前缀并转发（支持 SSE 流式）
pub async fn chat_completions(State(st): State<AppState>, Json(mut body): Json<Value>) -> ApiResult<Response> {
    if !body.is_object() { return Err(bad("请求体必须是 JSON 对象")); }
    let model = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let started = Instant::now();
    let cfg = st.config.read().await.clone();

    if model == "auto" && cfg.auto.enabled {
        return auto_chat(&st, body, stream, started, &cfg).await;
    }

    let (provider, origin) = match cfg.resolve(&model) {
        Some((p, m)) => (p.clone(), m),
        None => {
            let available: Vec<String> = cfg.aliases().into_iter().map(|(a, _)| a).collect();
            st.record("-", &model, 400, false, started.elapsed().as_millis() as u64, stream).await;
            return Err(bad(format!(
                "未知模型 `{}`。可用模型: {}", model,
                if available.is_empty() { "（暂无，请先在管理台启用提供商）".into() } else { available.join(", ") }
            )));
        }
    };
    let alias = provider.alias(&origin);
    let rule = effective_limit(&cfg, &alias);
    // 本地预判：达上限时不发上游；直接指定该别名则排队等窗口重置
    let (mut exceeded, mut view) = st.limit_reserve(&alias, rule.as_ref()).await;
    if exceeded {
        let wait = view.reset_secs.min(provider.timeout_secs);
        if wait > 0 { tokio::time::sleep(Duration::from_secs(wait)).await; }
        (exceeded, view) = st.limit_reserve(&alias, rule.as_ref()).await;
        if exceeded {
            st.record(&provider.name, &alias, 429, false, started.elapsed().as_millis() as u64, stream).await;
            return Ok(local_429(&format!("本地限流：{}（{}），窗口 {}s 后重置", alias, view.summary, view.reset_secs)));
        }
    }

    let req_id = st.begin_request(&provider.name, &alias, &origin, stream).await;
    body["model"] = json!(origin);
    st.set_phase(&req_id, Phase::Upstream).await;

    let resp = match attempt(&st, &provider, &body).await {
        Ok(r) => r,
        Err(e) => {
            st.fail_request(&req_id).await;
            st.record(&provider.name, &alias, e.status, false, started.elapsed().as_millis() as u64, stream).await;
            let code = StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_GATEWAY);
            return Ok((code, Json(error_body(&e.bytes, &e.reason))).into_response());
        }
    };
    forward_response(&st, resp, &alias, Some(&alias), &req_id, &provider.name, started, stream).await
}

/// auto：按配置顺序链逐个尝试，本地预判与 429 / 5xx / 超时都会换下一个
async fn auto_chat(st: &AppState, body: Value, stream: bool, started: Instant, cfg: &Config) -> ApiResult<Response> {
    let chain = cfg.auto_chain();
    let cooling = st.auto_cooldowns().await;
    let candidates: Vec<(Provider, String, String)> = chain.iter()
        .filter(|a| !cooling.contains_key(*a))
        .filter_map(|a| cfg.resolve(a).map(|(p, m)| (p.clone(), m, a.clone())))
        .collect();
    if candidates.is_empty() {
        let msg = if cooling.is_empty() {
            "auto: 顺序链为空，请先在「提供商与模型 → Auto 模型」加入模型".to_string()
        } else {
            format!("auto: 顺序链中 {} 个模型均在冷却中", cooling.len())
        };
        st.record("-", "auto", 503, false, started.elapsed().as_millis() as u64, stream).await;
        return Ok((StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": { "message": msg } }))).into_response());
    }

    // 一次客户端请求只对应链路里的一个小球
    let req_id = st.begin_request("auto", "auto", "", stream).await;
    let mut last_reason = String::new();
    let mut tried: Vec<String> = Vec::new();

    for (provider, origin, alias) in candidates {
        tried.push(alias.clone());
        let rule = effective_limit(cfg, &alias);
        let (exceeded, view) = st.limit_reserve(&alias, rule.as_ref()).await;
        if exceeded {
            // 本地预判到限流：视同 429，不请求上游，顺延并按窗口冷却
            let reason = format!("本地限流预判（{}）", view.summary);
            last_reason = format!("{}: {}", alias, reason);
            let cd = view.reset_secs.max(1);
            st.auto_attempt(&alias, 429, false, &reason, cd, true).await;
            continue;
        }
        st.bind_request(&req_id, &provider.name, "auto", &origin).await;
        st.set_phase(&req_id, Phase::Upstream).await;
        let mut b = body.clone();
        b["model"] = json!(origin);
        match attempt(st, &provider, &b).await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                st.auto_attempt(&alias, status, true, "命中", cooldown_for(rule.as_ref()), false).await;
                return forward_response(st, resp, "auto", Some(&alias), &req_id, &provider.name, started, stream).await;
            }
            Err(e) => {
                last_reason = format!("{}: {}", alias, e.reason);
                // 没预测到时的兜底：上游真 429/5xx 按该模型限流窗口冷却
                let cd = if e.status == 429 { cooldown_for(rule.as_ref()) } else { FALLBACK_COOLDOWN_SECS };
                st.auto_attempt(&alias, e.status, false, &e.reason, cd, e.retryable).await;
                st.record(&provider.name, &alias, e.status, false, started.elapsed().as_millis() as u64, stream).await;
                if e.retryable { continue; }
                st.fail_request(&req_id).await;
                let code = StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_GATEWAY);
                return Ok((code, Json(error_body(&e.bytes, &e.reason))).into_response());
            }
        }
    }
    st.fail_request(&req_id).await;
    Ok((StatusCode::SERVICE_UNAVAILABLE, Json(json!({
        "error": { "message": format!("auto: 顺序链全部不可用（{}）；最后失败：{}", tried.join(" → "), last_reason) }
    }))).into_response())
}

// ---------------------------------------------------------------- Auto 管理接口

#[derive(Debug, Deserialize)]
pub struct AutoInput {
    #[serde(default)] pub enabled: Option<bool>,
    #[serde(default)] pub order: Option<Vec<String>>,
}

/// GET /api/auto —— 顺序链、全量别名、限流配额、冷却倒计时、最近结果与命中计数
pub async fn get_auto(State(st): State<AppState>) -> Response {
    let cfg = st.config.read().await;
    let all: Vec<String> = cfg.aliases().into_iter().map(|(a, _)| a).collect();
    let items: Vec<(String, Option<LimitRule>)> = all.iter()
        .map(|a| (a.clone(), effective_limit(&cfg, a))).collect();
    let limits = st.limit_view_all(&items).await;
    let (hits, last, cooldown) = st.auto_view().await;
    ok_json(json!({
        "enabled": cfg.auto.enabled,
        "order": cfg.auto_chain(), "all": all,
        "hits": hits, "last": last, "cooldown": cooldown, "limits": limits,
    }))
}

/// PUT /api/auto —— 保存总开关与拖拽后的顺序链，即时写回 config.toml
pub async fn put_auto(State(st): State<AppState>, Json(i): Json<AutoInput>) -> ApiResult<Response> {
    let mut cfg = st.config.write().await;
    if let Some(v) = i.enabled { cfg.auto.enabled = v; }
    if let Some(o) = i.order {
        let all: Vec<String> = cfg.aliases().into_iter().map(|(a, _)| a).collect();
        let order: Vec<String> = o.into_iter().map(|x| x.trim().to_string())
            .filter(|x| all.contains(x)).collect();
        cfg.auto.order = Some(order);
    }
    cfg.save().map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ok_json(json!({ "enabled": cfg.auto.enabled, "order": cfg.auto_chain() })))
}

/// POST /api/auto/reset —— 清空冷却
pub async fn reset_auto(State(st): State<AppState>) -> Response {
    st.auto_reset_cooldown().await;
    ok_json(json!({ "ok": true }))
}

/// 转发 SSE，并把每个 data 事件里的 model 字段改回对外别名
fn patched_stream<S>(upstream: S, alias: String, st: AppState, req_id: String) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>>
where S: futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>> {
    async_stream::stream! {
        futures_util::pin_mut!(upstream);
        let mut buf = String::new();
        let mut first = true;
        let mut errored = false;
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(b) => {
                    if first { first = false; st.set_phase(&req_id, Phase::Writeback).await; }
                    buf.push_str(&String::from_utf8_lossy(&b));
                    loop {
                        let sep = buf.find("\n\n").map(|i| (i, 2))
                            .or_else(|| buf.find("\r\n\r\n").map(|i| (i, 4)));
                        match sep {
                            Some((pos, len)) => {
                                let event: String = buf.drain(..pos + len).collect();
                                yield Ok(axum::body::Bytes::from(patch_sse(&event, &alias)));
                            }
                            None => break,
                        }
                    }
                }
                Err(e) => {
                    errored = true;
                    yield Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
                }
            }
        }
        if !buf.is_empty() { yield Ok(axum::body::Bytes::from(patch_sse(&buf, &alias))); }
        if errored { st.fail_request(&req_id).await; } else { st.finish_request(&req_id).await; }
    }
}

fn patch_sse(event: &str, alias: &str) -> String {
    let mut out = String::with_capacity(event.len());
    for line in event.split_inclusive('\n') {
        let eol = if line.ends_with("\r\n") { 2 } else if line.ends_with('\n') { 1 } else { 0 };
        let (text, ending) = line.split_at(line.len() - eol);
        if let Some(rest) = text.trim_start().strip_prefix("data:") {
            let data = rest.trim();
            if data != "[DONE]" {
                if let Ok(mut v) = serde_json::from_str::<Value>(data) {
                    if v.is_object() {
                        v["model"] = json!(alias);
                        out.push_str("data: ");
                        out.push_str(&serde_json::to_string(&v).unwrap_or_else(|_| data.to_string()));
                        out.push_str(ending);
                        continue;
                    }
                }
            }
        }
        out.push_str(line);
    }
    out
}
