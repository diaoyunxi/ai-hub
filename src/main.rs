mod assets;
mod auth;
mod config;
mod handlers;
mod state;

use axum::middleware;
use axum::routing::{delete, get, post, put};
use axum::Router;
use tower_http::cors::{Any, CorsLayer};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ai_hub=info,tower_http=info".into()),
        )
        .init();

    let cfg = config::Config::load()?;
    let addr = format!("{}:{}", cfg.server.host, cfg.server.port);
    if cfg.auth.enabled() {
        println!("  登录保护: 已启用{}", if cfg.auth.protect_v1 { "（含 /v1 入口）" } else { "（仅管理台）" });
    }
    let st = state::AppState::new(cfg);

    // 允许任意来源调用 OpenAI 兼容接口与管理台
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        // 管理台 UI
        .route("/", get(assets::index))
        .route("/login", get(assets::login))
        .route("/app.css", get(assets::css))
        .route("/app.js", get(assets::js))
        // OpenAI 兼容统一入口
        .route("/v1/models", get(handlers::list_models))
        .route("/v1/chat/completions", post(handlers::chat_completions))
        // 登录
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/auth/status", get(auth::status))
        // 管理 API
        .route("/api/health", get(handlers::health))
        .route("/api/providers", get(handlers::list_providers).post(handlers::create_provider))
        .route("/api/providers/bulk", post(handlers::bulk_providers))
        .route("/api/providers/reorder", post(handlers::reorder_providers))
        .route("/api/providers/:id", put(handlers::update_provider).delete(handlers::delete_provider))
        .route("/api/providers/:id/toggle", post(handlers::toggle_provider))
        .route("/api/providers/:id/test", post(handlers::test_provider))
        .route("/api/stats", get(handlers::stats))
        .route("/api/activity", get(handlers::activity))
        .layer(middleware::from_fn_with_state(st.clone(), auth::guard))
        .layer(cors)
        .with_state(st);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("\n  AI Hub 已启动");
    println!("  管理台  : http://{}/", addr);
    println!("  模型列表: http://{}/v1/models", addr);
    println!("  对话接口: http://{}/v1/chat/completions", addr);
    println!("  配置文件: {}\n", config::Config::path().display());
    axum::serve(listener, app).await?;
    Ok(())
}
