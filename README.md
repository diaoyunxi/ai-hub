# AI Hub · 多 AI 提供商聚合网关

用 Rust 写的单端口聚合服务：把多个 AI 提供商（OpenAI 兼容协议）合并成一套 `/v1` 接口对外提供，并自带一套苹果样式液态玻璃管理台。

```
                        ┌──────────────────────────────┐
  客户端 ──────────────▶ │  AI Hub  :3000               │
  /v1/chat/completions  │  别名解析 → 路由 → 转发       │──▶ 通义千问 / DeepSeek / OpenAI …
                        └──────────────────────────────┘
```

## 核心能力

- **单端口统一服务**：`/v1/models`、`/v1/chat/completions`（含 SSE 流式转发）
- **模型别名重写**：对外名 = `@提供商名/原模型名`，原模型名里的 `/` 原样保留
- **多提供商管理**：增删改查、启停、连通性测试、批量操作、拖拽排序，改动即时写回 `config.toml`
- **登录密码**：可选的管理台密码（明文或 sha256 摘要）、会话 Cookie、登录页与退出登录
- **可观测**：请求统计、时间趋势、提供商分布、最近活动
- **液态玻璃管理台**：浅色/深色双主题、双 Tab、响应式、完整组件与状态体系（内嵌进二进制，无需额外前端服务）

### 别名规则

| 环节 | 示例 |
| --- | --- |
| 提供商名 | `qwen` |
| 原模型名 | `qwen/qwen3.5plus` |
| 对外名称 | `@qwen/qwen/qwen3.5plus` |

请求体里填 `@qwen/qwen/qwen3.5plus`，网关去掉 `@qwen/` 前缀还原成 `qwen/qwen3.5plus`，带上该提供商的 API Key 转发到它的 Base URL；响应体与 SSE 事件中的 `model` 字段会被改写回别名。不带 `@` 前缀时，会在已启用提供商里精确匹配原模型名。

## 快速开始

```bash
cargo run --release          # 或 cargo run
```

启动后：

- 管理台：`http://127.0.0.1:3000/`
- 模型列表：`http://127.0.0.1:3000/v1/models`
- 对话接口：`http://127.0.0.1:3000/v1/chat/completions`

首次运行若没有配置文件会自动生成带三家示例提供商的 `config.toml`（默认 `enabled = false`，避免误发请求），也可 `cp config.example.toml config.toml`。填好 `api_key` 并在管理台启用即可。可用 `AI_HUB_CONFIG=/path/to/config.toml` 指定配置路径。

> `config.toml` 已被 `.gitignore` 排除（会含 API Key 与登录密码），仓库只提交 `config.example.toml`。

调用示例：

```bash
curl http://127.0.0.1:3000/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "@qwen/qwen/qwen3.5plus",
    "messages": [{"role":"user","content":"你好"}],
    "stream": true
  }'
```

## 登录密码

在 `config.toml` 里填 `[auth]` 段即可启用管理台登录：

```toml
[auth]
password = "your-password"        # 明文，简单直接
# 或改用摘要，避免配置文件出现明文：
# echo -n 'your-password' | sha256sum
password_sha256 = ""
protect_v1 = false               # 是否连 /v1 统一入口一起保护
session_ttl_secs = 86400        # 会话有效期（秒）
```

- 两个密码字段都留空 = 不启用登录（保持旧行为）；`password_sha256` 优先于 `password`
- 启用后访问 `/` 会跳转到 `/login` 登录页；`/api/*` 未登录返回 401，前端自动跳回登录页
- 登录成功后下发 `HttpOnly; SameSite=Lax` 会话 Cookie，服务端内存保存会话并按 `session_ttl_secs` 过期；侧栏底部有「退出登录」
- **默认只保护管理台**，`/v1/models` 与 `/v1/chat/completions` 仍可自由调用，不破坏统一入口；设 `protect_v1 = true` 后，脚本可用登录响应里的 `token` 作为 `Authorization: Bearer <token>` 调用

```bash
TOKEN=$(curl -s http://127.0.0.1:3000/api/login \
  -H "Content-Type: application/json" -d '{"password":"your-password"}' | jq -r .token)
curl http://127.0.0.1:3000/v1/models -H "Authorization: Bearer $TOKEN"
```

> 会话 Cookie 未设 `Secure`，以便本地 `http://` 直接登录；若部署到公网，建议置于 HTTPS 反向代理之后或仅监听内网地址。

## 配置字段

| 字段 | 说明 |
| --- | --- |
| `name` | 前缀名，参与别名，不能含 `/ @` 或空白 |
| `base_url` | OpenAI 兼容端点，网关追加 `/chat/completions`、`/models` |
| `api_key` | 该提供商密钥，仅存于服务端配置文件 |
| `models` | 需要暴露的原模型名列表，可含 `/` |
| `enabled` / `color` / `timeout_secs` | 启用状态、UI 强调色、超时秒数 |
| `[auth]` 段 | `password` / `password_sha256` / `protect_v1` / `session_ttl_secs`，见「登录密码」 |

## 接口一览

| 接口 | 用途 |
| --- | --- |
| `GET /v1/models`、`POST /v1/chat/completions` | OpenAI 兼容统一入口 |
| `GET /login` | 登录页（液态玻璃，跟随明暗主题） |
| `POST /api/login`、`/api/logout` | 密码登录 / 退出登录 |
| `GET /api/auth/status` | 是否启用密码、是否保护 /v1 |
| `GET/POST /api/providers` | 提供商列表 / 新增 |
| `PUT/DELETE /api/providers/:id` | 修改 / 删除 |
| `POST /api/providers/:id/toggle`、`:id/test` | 启停 / 连通性测试 |
| `POST /api/providers/bulk`、`/reorder` | 批量操作 / 拖拽排序落盘 |
| `GET /api/stats`、`/api/activity`、`/api/health` | 统计 / 活动 / 健康检查 |

## 管理台设计

- **视觉**：半透明磨砂玻璃、背景模糊透层、高光边缘与折射质感、连续圆角、悬浮层级、语义化颜色与渐变、圆角/间距分级、明暗双主题
- **结构**：顶部导航栏与搜索、可折叠侧边栏、双 Tab（总览 / 提供商与模型）、统计卡片、首页图表与请求链路示意、最近活动、快捷操作、筛选器、表格与批量操作
- **请求链路示意**：左侧入口线 → 当前应用图标 → 提供商节点 → 模型节点；线上一个发光点沿链路移动，到达的节点亮起，支持双向与暂停。**点运动速度与真实传输速度无关，仅作示例**
- **组件**：卡片（标题/图片/底部/可点击/悬停）、表单（多输入类型、必填、帮助文本、实时校验）、弹窗（自定义标题/宽度/全屏/按钮、拖拽、遮罩与 ESC 关闭）、按钮样式库（变体/图标/分组/下拉）
- **状态与动效**：加载旋转、错误/空/禁用、异步关闭确认、悬停放大与阴影、淡入淡出、Tab 切换、排序、分页、全选、拖拽
- **响应式**：1280 / 1024 / 860 / 760 / 640 / 420 断点，移动端侧栏抽屉、表格转卡片、图片裁剪

侧栏「组件预览」可打开全屏设计系统画廊；「接口文档」可查看别名规则与 curl 示例。

## 离线预览

不启动 Rust 服务，直接浏览器打开 `assets/index.html` 也能预览整套 UI：前端检测不到后端时自动进入演示模式，用内置示例数据渲染图表、拓扑与表格，增删改仅在本地生效。

## 目录结构

```
ai-hub/
├── Cargo.toml
├── config.example.toml  # 配置模板；本地 config.toml 不入库
├── src/
│   ├── main.rs        # 路由与启动
│   ├── config.rs      # 配置结构、别名解析、落盘
│   ├── state.rs       # 共享状态、统计与活动记录
│   ├── auth.rs        # 登录守卫、会话、密码校验
│   ├── handlers.rs    # 转发 / SSE 改写 / 管理 API
│   └── assets.rs      # 内嵌静态资源
└── assets/
    ├── index.html     # 管理台结构
    ├── login.html     # 登录页
    ├── app.css        # 液态玻璃设计系统
    └── app.js         # 交互、图表、拓扑动画
```

技术栈：Rust 2021 + axum + tokio + reqwest(rustls) + serde/toml + sha2；前端为零依赖原生 HTML/CSS/JS，编译期通过 `include_str!` 内嵌。目前仅实现 OpenAI 兼容协议（`protocol` 字段预留扩展）。
