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
- **默认启用登录密码**：首次运行强制引导 `/setup` 设置密码，sha256 摘要落盘，会话 Cookie + 退出登录
- **WebUI 即服务本身**：浏览器直接访问监听端口就能打开同一套管理台，无需额外前端进程或端口；默认监听 `0.0.0.0`，适配局域网/远程访问
- **可观测**：请求统计、时间趋势、提供商分布、最近活动
- **液态玻璃管理台**：浅色/深色双主题、三 Tab（含独立接口文档页）与 Auto 顺序链子页、响应式、完整组件与状态体系（内嵌进二进制，无需额外前端服务）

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

首次运行会生成 `config.toml`（含三家示例提供商，`enabled = false`），并进入**首次设置模式**：

1. 浏览器打开 `http://127.0.0.1:3000/`，自动跳转到 `/setup` 首次设置页
2. 设置至少 8 位、含字母与数字的密码 → 写入 `config.toml` 的 `password_sha256` 并 `setup_completed = true`
3. 自动签发会话、进入管理台；此后访问 `/` 需登录（`/login`）

未设置完成前，除 `/setup`、登录与静态资源外的所有业务接口都返回 503，避免服务暴露在无密码状态。也可在终端用 `AI_HUB_INIT_PASSWORD='YourPass123' cargo run` 一次性完成无人值守配置。

> `config.toml` 已被 `.gitignore` 排除（会含 API Key 与密码摘要），仓库只提交 `config.example.toml`；可用 `AI_HUB_CONFIG=/path/to/config.toml` 指定路径。

## 界面预览

> 图片由 CI 用无头浏览器自动截图生成，放在 `screenshots/`，每次推送到 `main` 覆盖替换；截图回写提交带 `[skip ci]`，不会再次触发 CI。

**总览 · 浅色 / 深色**

![总览浅色](screenshots/overview-light.png)
![总览深色](screenshots/overview-dark.png)

**请求链路：真实 / 演示两种状态（默认真实）**

![链路演示模式](screenshots/overview-demo.png)

> 上面的总览浅色/深色图为「真实」状态：一个小球对应一个正在处理的请求，分别处于去程、模型节点停留、回程；`overview-demo.png` 为「演示」状态：每秒随机 1~3 个球流向随机提供商与模型。

**提供商与模型：已添加 / 添加子导航**

![提供商与模型](screenshots/providers.png)
![常用提供商添加页](screenshots/providers-add.png)

**填好 Base URL 的添加弹窗 / 自定义表单**

![常用提供商预填弹窗](screenshots/provider-prefill.png)
![添加提供商 · 从上游获取并勾选模型](screenshots/provider-form.png)

**Auto 模型页（顺序链 / 冷却 / 命中统计）**

![Auto 模型](screenshots/auto.png)

**接口文档（独立页面）**

![接口文档](screenshots/docs.png)
![接口文档深色](screenshots/docs-dark.png)

<details>
<summary>展开更多界面截图</summary>

![首次设置](screenshots/setup-light.png)
![登录页](screenshots/login-light.png)
![深色表格页](screenshots/providers-dark.png)
![深色首次设置](screenshots/setup-dark.png)
![深色登录页](screenshots/login-dark.png)
![移动端总览](screenshots/overview-mobile.png)
![移动端表格](screenshots/providers-mobile.png)
![移动端首次设置](screenshots/setup-mobile.png)
![移动端登录](screenshots/login-mobile.png)

</details>

## 登录密码与首次设置

```toml
[auth]
password = ""                  # 明文，优先级低于 password_sha256
password_sha256 = ""           # 首次设置写入的摘要，避免明文
protect_v1 = true              # 远程可访问时默认连 /v1 一起保护
session_ttl_secs = 86400       # 会话有效期（秒）
setup_completed = false        # 首次设置完成后自动置 true
```

- 密码要求 ≥8 位且含字母与数字；`POST /api/setup` 只允许调用一次（在写锁内检查，避免并发绕过）
- 认证配置每次请求从共享配置读取，首次设置写完立即生效，无需重启
- 登录成功下发 `HttpOnly; SameSite=Lax` 会话 Cookie（HTTPS 反代下自动追加 `Secure`），服务端内存保存会话并按 TTL 过期；侧栏底部可退出登录
- `password_sha256` 优先于 `password`；手工清空两个密码字段可关闭登录（不建议在公网这么做）

## 远程 / WebUI 访问

**浏览器直接访问监听端口就是管理台**：前端静态资源编译期内嵌进二进制，`/` 与 `/api` 同源，不需要另起前端服务或端口。默认 `host = "0.0.0.0"`，局域网设备用 `http://<本机IP>:3000/` 即可打开同一套 UI；启动日志会打印本机与局域网地址。

- 只想本机访问：把 `host` 改为 `127.0.0.1`，或运行时 `AI_HUB_HOST=127.0.0.1 AI_HUB_PORT=8080 cargo run`（不写回配置文件）
- 前端所有请求走相对路径，图表、SSE 流式、拓扑动画、响应式布局在任意 host/port 下表现一致；CORS 允许任意来源调用 `/api` 与 `/v1`
- `protect_v1 = true` 时远程脚本用登录返回的 token 作 Bearer 调用，浏览器 UI 用 Cookie；OpenAI 兼容客户端可把 token 当作 API Key 填入

```bash
TOKEN=$(curl -s http://127.0.0.1:3000/api/login \
  -H "Content-Type: application/json" -d '{"password":"YourPass123"}' | jq -r .token)
curl http://192.168.1.10:3000/v1/chat/completions \
  -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"model":"@qwen/qwen/qwen3.5plus","messages":[{"role":"user","content":"你好"}]}'
```

> 局域网 `http://` 直连时密码为明文传输，且 Cookie 不加 `Secure`；部署到公网建议置于 HTTPS 反向代理之后（识别 `X-Forwarded-Proto: https` 自动加 `Secure`），并限制来源 IP。

## 配置字段

| 字段 | 说明 |
| --- | --- |
| `name` | 前缀名，参与别名，不能含 `/ @` 或空白 |
| `base_url` | OpenAI 兼容端点，网关追加 `/chat/completions`、`/models` |
| `api_key` | 该提供商密钥，仅存于服务端配置文件 |
| `models` | 从上游 `/models` 获取并勾选加入的原模型名，可含 `/`；允许为空 |
| `enabled` / `color` / `timeout_secs` | 启用状态、UI 强调色（色相环选择）、超时秒数 |
| `api_keys` | API Key 列表，按固定顺序优先；旧版单值 `api_key` 自动迁移 |
| `limit` / `model_limits` | 时间窗口限流规则（窗口秒数、上限、滑动/固定、请求数/Token、shared/per_key 作用域），模型级覆盖提供商级 |
| `[server]` 段 | `host` 默认 `0.0.0.0`、`port` 默认 3000；可用 `AI_HUB_HOST` / `AI_HUB_PORT` 覆盖 |
| `[auth]` 段 | `password` / `password_sha256` / `protect_v1` / `session_ttl_secs` / `setup_completed`，见「登录密码与首次设置」 |

## 接口一览

| 接口 | 用途 |
| --- | --- |
| `GET /v1/models`、`POST /v1/chat/completions` | OpenAI 兼容统一入口；`model: "auto"` 走顺序链自动切换 |
| `GET/PUT /api/auto`、`POST /api/auto/reset` | Auto 顺序链、开关与运行信息 / 保存 / 清空冷却 |
| `GET /`、`/login`、`/setup` | 管理台 / 登录页 / 首次设置页（同款液态玻璃 UI） |
| `POST /api/setup` | 首次运行配置密码，签发会话 |
| `POST /api/login`、`/api/logout` | 密码登录 / 退出登录 |
| `GET /api/auth/status` | 是否启用密码、是否保护 /v1、是否需要首次设置 |
| `GET/POST /api/providers` | 提供商列表 / 新增 |
| `PUT/DELETE /api/providers/:id` | 修改 / 删除 |
| `POST /api/providers/:id/toggle`、`:id/test` | 启停 / 连通性测试 |
| `POST /api/providers/fetch-models` | 用表单里的临时凭据拉取上游模型（新增时凭据未落盘，不写回配置） |
| `GET /api/providers/:id/models` | 用已保存凭据拉取上游模型，兼容多种 `/models` 返回格式 |
| `POST /api/providers/bulk`、`/reorder` | 批量操作 / 拖拽排序落盘 |
| `GET /api/stats`、`/api/activity`、`/api/health` | 统计 / 活动 / 健康检查 |
| `GET /api/requests/active` | 正在处理的请求与各阶段历史平均耗时（拓扑真实模式数据源） |

## 管理台设计

- **视觉**：半透明磨砂玻璃、背景模糊透层、高光边缘与折射质感、连续圆角、悬浮层级、语义化颜色与渐变、圆角/间距分级、明暗双主题
- **结构**：顶部导航栏与搜索、固定宽度扁平侧边栏（总览 / 提供商与模型 / 接口文档 三项，移动端为抽屉）、三 Tab 与侧栏双向同步、独立接口文档页、统计卡片、首页图表与请求链路示意、最近活动、快捷操作、筛选器、表格与批量操作
- **Auto 模型（页内二级子页）**：对所有已加入模型按拖拽顺序组成顺序链；请求 `model: "auto"` 时依次转发，本地限流预判命中、上游 429 / 5xx / 超时都会换下一个；冷却时长取自该模型生效的限流窗口（未配置规则时内置 60 秒兜底）。页面提供启用总开关、移出/加入、剩余配额与窗口重置倒计时、冷却倒计时、最近一次结果与命中计数、重置冷却。顺序链存为 `[auto] order` 别名列表，即时写回 `config.toml`
- **限流规则（时间窗口）**：在添加/编辑提供商弹窗里配置提供商级默认规则，模型勾选列表每项可展开单独覆盖；字段含启用、窗口秒数、上限、窗口类型（滑动/固定）、计量维度（请求数/Token）与作用域下拉（整体共享 / 单 Key 分别计）。API Key 输入框支持一行一个或逗号分隔配置多个，按固定顺序优先并记住当前 Key；作用域为「单 Key 分别计」时每个 Key 各自一个窗口，本地预判超限或上游 429 都自动跳到下一个 Key，全部 Key 不可用才换模型（auto）。直接指定该别名的请求在全部 Key 受限时排队等窗口重置。auto 命中与直接调用合并计数，计数落盘到 `ai-hub-limits.json`（只存 key 指纹，不存明文），Auto 页逐 Key 显示剩余次数、窗口重置与冷却倒计时。未预判到却被上游 429 时按该模型限流窗口冷却
- **添加页（页内二级子导航）**：「提供商与模型」面板内分「已添加 / 添加 / Auto 模型」；添加页内置 8 家常用提供商卡片（OpenAI、DeepSeek、阿里云百炼、Moonshot、智谱、硅基流动、火山方舟、Google Gemini），每张给出官方 API Key 控制台跳转链接，点「添加」打开已预填前缀名/展示名/Base URL 的弹窗，填入 API Key 后从上游拉模型勾选；另有「自定义提供商」空白入口。Base URL 与密钥入口按各平台官方文档核对，实际以官方控制台为准
- **请求链路示意（两种状态，默认真实）**：左侧入口线 → 当前应用图标 → 提供商节点 → 模型节点；拓扑卡片头部可切「真实 / 演示」
  - **真实**：一个小球对应一个正在处理的请求，球数与活动请求数相当；后端按 4 阶段（网关 → 上游 → 返回 → 回写）上报，球按各阶段真实耗时推进，段真实、段内匀速；在模型节点停留直到收到返回再折返，请求消失即消失
  - **演示**：每秒随机 1~3 个球，各自随机流向已启用提供商与模型，模拟上游停留后折返；**速度与真实传输速度无关，仅作示例**
  - 球经过节点采用「淡出 → 另一端淡入」，消除到达节点后瞬移到另一端的跳变；阶段切换必须接上，快速移动补完且速度由快逐渐变慢；失败/超时的球继续移动、逐渐变红并淡化消失，速度同步渐慢
  - 节点亮起表示有球经过或停留；「双向」开关仅作用于演示模式
- **组件**：卡片（标题/图片/底部/可点击/悬停）、表单（多输入类型、必填、帮助文本、实时校验）、弹窗（自定义标题/宽度/按钮、拖拽、遮罩与 ESC 关闭）
- **强调色选择**：用连续色相环点击/拖拽取色相，下方预设点一键选用；色相 / 饱和度 / 亮度三个滑块默认常驻并与色环实时联动，可折叠收起，同时显示当前色预览与只读 HEX，不提供手填颜色输入框。旧配置里的自定义 HEX 会收进预设点，未重新选色时原样写回
- **模型接入流程**：在添加/编辑弹窗填好 Base URL 与 API Key 后点「从上游获取模型」，后端代拉上游 `/models`（浏览器不直连、密钥不暴露），展示复选框列表；支持搜索、全选/反选、清空与已选计数，只把勾选的模型写入配置。没拉取时保留原有模型；拉取后**以上游列表为准**（上游下线的自动移除，新增的默认不勾选）；允许 0 个模型直接保存。表格操作列「刷新模型」会用上游列表直接覆盖
- **状态与动效**：加载旋转、错误/空/禁用、异步关闭确认、悬停放大与阴影、淡入淡出、Tab 切换、排序、分页、全选、拖拽
- **响应式**：1280 / 1024 / 860 / 760 / 640 / 420 断点，移动端侧栏抽屉、表格转卡片、图片裁剪

「接口文档」是独立页面，可查看别名规则、调用示例与接口一览。

## 离线预览

不启动 Rust 服务，直接浏览器打开 `assets/index.html` 可预览整套 UI 的界面布局与交互组件。数据图表、拓扑与列表需通过服务端口访问后端 API 获取实时数据；上游模型拉取由服务端代发，离线打开时不可用。首次设置与登录只在通过服务端口访问时生效。

## CI / 自动发布

推送到 `main`（或手动触发）时 `.github/workflows/ci.yml` 会执行三件事：

- **build**：Linux / Windows 两平台 `cargo build --release`，产物命名 `ai-hub-<短哈希>-<target>`
- **release**：版本号即本次提交哈希 `${{ github.sha }}`，tag 为 `v<提交哈希>`（GitHub 禁止纯 40 位十六进制作 tag），上传全部平台可执行文件；用 `gh` CLI 幂等处理，重跑不会因版本已存在而失败
- **screenshots**：先安装 CJK 字体（Ubuntu runner 默认无中文字体，会导致截图出现方块字），再运行 `scripts/capture_screenshots.py`，用无头 Chrome 渲染 19 个界面状态（真实/演示链路、明暗主题、三 Tab 页面、已添加/添加/Auto 子页、表单弹窗、接口文档页、登录、首次设置、移动端），输出到 `screenshots/` 直接替换现有图片，最后以 `[skip ci]` 提交回仓库。脚本启动时会用 `fc-list` 自检中文字体，缺失则直接报错。无头浏览器虚拟时间下 `requestAnimationFrame` 不推进，脚本会注入 `setTimeout` 版 rAF 垫片让链路小球动画在截图里可见；并注入一份模拟 API（提供商、活动请求、统计），使真实/演示两态素材都有完整拓扑

截图提交同时受两重保护不会触发 CI：commit message 含 `[skip ci]`（GitHub Actions 官方跳过标记），且 `GITHUB_TOKEN` 发起的推送本身不会触发新工作流。本地也可自行刷新素材：

```bash
python3 scripts/capture_screenshots.py --out screenshots   # 自动探测 Chrome/Chromium
```

## 目录结构

```
ai-hub/
├── Cargo.toml
├── config.example.toml  # 配置模板；本地 config.toml 不入库
├── .github/workflows/ci.yml          # 构建发布 + 界面截图
├── scripts/capture_screenshots.py    # 无头浏览器截图脚本
├── screenshots/          # 自动生成的 README 素材（CI 覆盖替换）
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
    ├── setup.html     # 首次设置页
    ├── app.css        # 液态玻璃设计系统
    └── app.js         # 交互、图表、拓扑动画
```

仓库：https://github.com/diaoyunxi/ai-hub （公开）

技术栈：Rust 2021 + axum + tokio + reqwest(rustls) + serde/toml + sha2；前端为零依赖原生 HTML/CSS/JS，编译期通过 `include_str!` 内嵌。目前仅实现 OpenAI 兼容协议（`protocol` 字段预留扩展）。
