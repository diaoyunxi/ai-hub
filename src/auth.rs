use crate::config::AuthConfig;
use crate::state::AppState;
use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const COOKIE_NAME: &str = "aihub_session";

type Sessions = Arc<Mutex<HashMap<String, Instant>>>;

#[derive(Clone)]
pub struct AuthState {
    pub cfg: AuthConfig,
    pub sessions: Sessions,
}

impl AuthState {
    pub fn new(cfg: AuthConfig) -> Self {
        Self { cfg, sessions: Arc::new(Mutex::new(HashMap::new())) }
    }

    fn ttl(&self) -> Duration { Duration::from_secs(self.cfg.session_ttl_secs.max(60)) }

    /// 从 Cookie 或 Authorization: Bearer 中提取会话 token
    pub fn extract_token(&self, req: &Request) -> Option<String> {
        let headers = req.headers();
        if let Some(raw) = headers.get(header::COOKIE) {
            if let Ok(s) = raw.to_str() {
                let prefix = format!("{}=", COOKIE_NAME);
                for part in s.split(';').map(str::trim) {
                    if let Some(v) = part.strip_prefix(prefix.as_str()) {
                        if !v.is_empty() { return Some(v.to_string()); }
                    }
                }
            }
        }
        if let Some(raw) = headers.get(header::AUTHORIZATION) {
            if let Ok(s) = raw.to_str() {
                let v = s.strip_prefix("Bearer ").unwrap_or("").trim();
                if !v.is_empty() { return Some(v.to_string()); }
            }
        }
        None
    }

    pub async fn valid(&self, token: &str) -> bool {
        let mut m = self.sessions.lock().await;
        m.retain(|_, t| t.elapsed() < self.ttl());
        m.contains_key(token)
    }

    async fn issue(&self) -> String {
        let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
        self.sessions.lock().await.insert(token.clone(), Instant::now());
        token
    }

    pub async fn revoke(&self, token: &str) {
        self.sessions.lock().await.remove(token);
    }
}

fn unauth() -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": "未登录或登录已过期，请重新登录" }))).into_response()
}

/// 全局守卫：管理台页面与 /api 需要登录，/v1 默认保持开放以便对外提供服务
pub async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let auth = &st.auth;
    let path = req.uri().path().to_string();

    // 无需登录的公共入口
    let public = matches!(path.as_str(),
        "/login" | "/app.css" | "/app.js" | "/api/login" | "/api/health" | "/api/auth/status");
    if public || !auth.cfg.enabled() { return next.run(req).await; }
    if path.starts_with("/v1/") && !auth.cfg.protect_v1 { return next.run(req).await; }

    let ok = match auth.extract_token(&req) {
        Some(t) => auth.valid(&t).await,
        None => false,
    };
    if ok { return next.run(req).await; }

    if path == "/" { return Redirect::temporary("/login").into_response(); }
    unauth()
}

#[derive(Debug, Deserialize)]
pub struct LoginInput { pub password: String }

pub async fn login(State(st): State<AppState>, Json(input): Json<LoginInput>) -> Response {
    let auth = &st.auth;
    if !auth.cfg.enabled() {
        // 未启用密码时，登录接口仅作状态返回
        return Json(json!({ "ok": true, "auth_enabled": false })).into_response();
    }
    if !auth.cfg.verify(&input.password) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "密码错误" }))).into_response();
    }
    let token = auth.issue().await;
    let cookie = format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        COOKIE_NAME, token, auth.cfg.session_ttl_secs.max(60)
    );
    ([(header::SET_COOKIE, cookie.as_str())],
        Json(json!({ "ok": true, "auth_enabled": true, "token": token }))).into_response()
}

pub async fn logout(State(st): State<AppState>, req: Request) -> Response {
    let auth = &st.auth;
    if let Some(t) = auth.extract_token(&req) { auth.revoke(&t).await; }
    let expired = format!("{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0", COOKIE_NAME);
    ([(header::SET_COOKIE, expired.as_str())], Json(json!({ "ok": true }))).into_response()
}

pub async fn status(State(st): State<AppState>) -> Response {
    Json(json!({ "auth_enabled": st.auth.cfg.enabled(), "protect_v1": st.auth.cfg.protect_v1 })).into_response()
}
