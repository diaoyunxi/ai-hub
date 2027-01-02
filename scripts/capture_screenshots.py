#!/usr/bin/env python3
"""用无头浏览器渲染管理台所有界面并截图，输出到 screenshots/ 作为 README 素材。

与本地预览使用的渲染方式一致：把 html 里的相对资源路径改写为 file:// 绝对路径，
通过注入脚本触发 Tab / 弹窗 / 深色主题 / 移动端等状态，再用 chromium 截图。
无需启动 Rust 服务：注入一份模拟 API 让链路拓扑有提供商与活动请求。

无头浏览器在 --virtual-time-budget 下不会推进 requestAnimationFrame，
故注入 setTimeout 版 rAF 垫片，让链路小球动画在截图里可见。

用法:
    python3 scripts/capture_screenshots.py                     # 自动探测浏览器
    python3 scripts/capture_screenshots.py --chrome /path/to/chrome --out screenshots
"""
import argparse
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

DARK = """setTimeout(()=>{document.documentElement.dataset.theme='dark';
const s=document.createElement('style');
s.textContent='*,*::before,*::after{transition:none!important;animation:none!important}';
document.head.appendChild(s)},700)"""
TAB = """setTimeout(()=>document.querySelector('.tab[data-tab="providers"]').click(),600)"""
# 虚拟时间下 CSS 淡入动画不推进，截图前关掉弹窗动画让其直接呈现最终态
# 弹窗表单：切到提供商页 → 添加子页 → 自定义提供商 → 拉模型勾选
FORM = """setTimeout(()=>{const s=document.createElement('style');
s.textContent='.modal-overlay,.modal-overlay *{animation:none!important;transition:none!important}.modal{max-height:96vh!important}';
document.head.appendChild(s)},100);
setTimeout(()=>document.querySelector('.tab[data-tab="providers"]').click(),600);
setTimeout(()=>document.querySelector('.subnav__item[data-sub="add"]').click(),900);
setTimeout(()=>document.getElementById('customProviderBtn').click(),1200);
setTimeout(()=>document.getElementById('fetchModelsBtn')?.click(),1900);
setTimeout(()=>document.querySelectorAll('#modelList input[data-model]').forEach((el,i)=>{if(i<3)el.click()}),2400)"""
# 接口文档独立页面
DOCS = """setTimeout(()=>document.querySelector('.tab[data-tab="docs"]').click(),600)"""
AUTO = """setTimeout(()=>document.querySelector('.tab[data-tab="providers"]').click(),600);
setTimeout(()=>document.querySelector('.subnav__item[data-sub="auto"]').click(),900)"""
# 常用提供商添加页
ADD = """setTimeout(()=>document.querySelector('.tab[data-tab="providers"]').click(),600);
setTimeout(()=>document.querySelector('.subnav__item[data-sub="add"]').click(),900)"""
# 常用提供商卡片点开的预填弹窗
PREFILL = ADD + """;
setTimeout(()=>{const s=document.createElement('style');
s.textContent='.modal-overlay,.modal-overlay *{animation:none!important;transition:none!important}.modal{max-height:96vh!important}';
document.head.appendChild(s)},100);
setTimeout(()=>document.querySelector('[data-catalog-add="deepseek"]').click(),1300)"""
DEMO = """setTimeout(()=>document.getElementById('topoModeDemo').click(),500)"""

# 注入到 <head>：rAF 垫片必须在 app.js 之前生效
RAF_SHIM = """
window.__aihub_vt = 0;
window.requestAnimationFrame = function(cb){ return setTimeout(function(){
  window.__aihub_vt += 16; cb(window.__aihub_vt);
}, 16); };
window.cancelAnimationFrame = function(id){ clearTimeout(id); };
"""

# 注入到 <head>：模拟已连上服务的 API，使真实/演示两态都有完整拓扑
MOCK_API = """
window.__aihub_t0 = Date.now();
window.fetch = async function(url, opt){
  const j = (o) => ({status:200, ok:true, json:async()=>o});
  const providers = [
    {id:'qwen',name:'qwen',display_name:'通义千问',base_url:'https://x/v1',api_keys:['sk-qwen-aaaaa','sk-qwen-bbbbb'],
     models:['qwen/qwen3.5plus','qwen-plus'],enabled:true,color:'#7c6cff',timeout_secs:120,aliases:[],
     key_hints:['••••aaaa','••••bbbb'],key_count:2,model_count:2,
     limit:{kind:'time',enabled:true,window_secs:60,max_requests:20,window_kind:'sliding',metric:'requests',scope:'per_key'}},
    {id:'deepseek',name:'deepseek',display_name:'DeepSeek',base_url:'https://y/v1',api_keys:['sk-deepseek-cccc'],
     models:['deepseek-chat','deepseek-reasoner'],enabled:true,color:'#4d8dff',timeout_secs:120,aliases:[],
     key_hints:['••••cccc'],key_count:1,model_count:2}
  ];
  if (url.includes('/api/auth/status')) return j({auth_enabled:false,setup_required:false});
  if (url.includes('/api/auto/reset')) return j({ok:true});
  if (url.includes('/api/auto')) return j({
    enabled:true, cooldown_secs:60,
    order:['@qwen/qwen/qwen3.5plus','@deepseek/deepseek-chat','@qwen/qwen-plus'],
    all:['@qwen/qwen/qwen3.5plus','@qwen/qwen-plus','@deepseek/deepseek-chat','@deepseek/deepseek-reasoner'],
    hits:{'@qwen/qwen/qwen3.5plus':128,'@deepseek/deepseek-chat':47},
    last:{'@qwen/qwen/qwen3.5plus':{ok:true,status:200,at:'10:32:11',reason:'命中'},
      '@deepseek/deepseek-chat':{ok:false,status:429,at:'10:31:58',reason:'上游限流 429'}},
    cooldown:{'@deepseek/deepseek-chat':42},
    limits:{
      '@qwen/qwen/qwen3.5plus':{enabled:true,used:3,max:20,remaining:17,reset_secs:38,summary:'60秒内 滑动窗口 最多 20 次'},
      '@qwen/qwen-plus':{enabled:true,used:5,max:5,remaining:0,reset_secs:24,summary:'60秒内 固定窗口 最多 5 次'},
      '@deepseek/deepseek-chat':{enabled:true,used:8,max:10,remaining:2,reset_secs:51,summary:'60秒内 滑动窗口 最多 10 次'},
      '@deepseek/deepseek-reasoner':{enabled:false,used:0,max:0,remaining:0,reset_secs:0,summary:'未配置'}},
    key_limits:{
      '@qwen/qwen/qwen3.5plus':[
        {label:'••••aaaa',enabled:true,used:3,max:20,remaining:17,reset_secs:38,cooling:0},
        {label:'••••bbbb',enabled:true,used:20,max:20,remaining:0,reset_secs:12,cooling:42}],
      '@qwen/qwen-plus':[{label:'整体 · 2 个 Key',enabled:true,used:5,max:5,remaining:0,reset_secs:24,cooling:0}],
      '@deepseek/deepseek-chat':[{label:'整体',enabled:true,used:8,max:10,remaining:2,reset_secs:51,cooling:0}],
      '@deepseek/deepseek-reasoner':[{label:'整体',enabled:false,used:0,max:0,remaining:0,reset_secs:0,cooling:0}]}});
  if (url.includes('/api/providers/fetch-models') || url.includes('/api/providers/') && url.endsWith('/models'))
    return j({data:['qwen/qwen3.5plus','qwen-plus','qwen-turbo','qwen-max','qwen-vl-plus','deepseek-chat','deepseek-reasoner','gpt-4o-mini'],count:8});
  if (url.includes('/api/providers')) return j({data:providers});
  if (url.includes('/api/requests/active')){
    const t = (Date.now()-window.__aihub_t0);
    return j({data:[
      {id:'req-a',provider:'qwen',model:'@qwen/qwen/qwen3.5plus',origin_model:'qwen/qwen3.5plus',
       phase:'gateway',phase_ms:2600,total_ms:t,durations_ms:[0,0,0,0],stream:false,failed:false,done:false},
      {id:'req-b',provider:'deepseek',model:'@deepseek/deepseek-chat',origin_model:'deepseek-chat',
       phase:'upstream',phase_ms:1800,total_ms:t,durations_ms:[280,0,0,0],stream:true,failed:false,done:false},
      {id:'req-c',provider:'qwen',model:'@qwen/qwen-plus',origin_model:'qwen-plus',
       phase:'response',phase_ms:2100,total_ms:t,durations_ms:[310,1400,0,0],stream:false,failed:false,done:false}
    ], avg_ms:{gateway:6000,upstream:4000,response:5000,writeback:250}});
  }
  if (url.includes('/api/stats')) return j({total:128,success:121,failed:7,avg_latency_ms:842,
    uptime_secs:5400,providers_enabled:2,models_total:4,
    series:[{minute:'10:0'+String(k%10),total:12+k,success:11+k,failed:1} for k in []],
    by_provider:[{name:'qwen',count:84},{name:'deepseek',count:44}],by_model:[]});
  if (url.includes('/api/activity')) return j({data:[
    {id:'a',time:'10:32:11',provider:'qwen',model:'@qwen/qwen/qwen3.5plus',status:200,ok:true,latency_ms:812,stream:true,direction:'request'}]});
  return j({});
};
"""
# 修正上面 Python 风格列表推导为非 JS 语法
MOCK_API = MOCK_API.replace("series:[{minute:'10:0'+String(k%10),total:12+k,success:11+k,failed:1} for k in []],",
                             "series:[{minute:'10:32',total:18,success:17,failed:1}],")

# (文件名, 源页面, 注入脚本, 窗口大小, 虚拟时间预算)
SHOTS = [
    ("overview-light",  "index.html", None,          (1440, 1400), 3500),
    ("overview-dark",   "index.html", DARK,          (1440, 1400), 3500),
    ("overview-demo",   "index.html", DEMO,          (1440, 1400), 6000),
    ("providers",       "index.html", TAB,           (1440, 1200), 3500),
    ("providers-dark",  "index.html", TAB + ";" + DARK, (1440, 1200), 3500),
    ("provider-form",   "index.html", FORM,          (1440, 1600), 3500),
    ("docs",            "index.html", DOCS,          (1440, 1400), 3500),
    ("providers-add",   "index.html", ADD,           (1440, 1400), 3500),
    ("auto",            "index.html", AUTO,          (1440, 1200), 3500),
    ("provider-prefill","index.html", PREFILL,       (1440, 1600), 4000),
    ("docs-dark",       "index.html", DOCS + ";" + DARK, (1440, 1400), 3500),
    ("overview-mobile", "index.html", None,          (390, 844),  3000),
    ("providers-mobile","index.html", TAB,           (390, 844),  3000),
    ("login-light",     "login.html", None,          (1280, 900),  3000),
    ("login-dark",      "login.html", DARK,          (1280, 900),  3000),
    ("login-mobile",    "login.html", None,          (390, 844),  3000),
    ("setup-light",     "setup.html", None,          (1280, 900),  3000),
    ("setup-dark",      "setup.html", DARK,          (1280, 900),  3000),
    ("setup-mobile",    "setup.html", None,          (390, 844),  3000),
]


def find_chrome(explicit=None):
    if explicit:
        return explicit
    for name in ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser"):
        p = shutil.which(name)
        if p:
            return p
    sys.exit("未找到 Chrome/Chromium，请用 --chrome 指定路径")


def check_cjk_fonts():
    """系统无中文字体时直接报错，避免静默产出豆腐块截图。
    fc-list 仅存在于 Linux；CI 的 ubuntu runner 已安装 CJK 字体。"""
    if not shutil.which("fc-list"):
        return
    r = subprocess.run(["fc-list", ":lang=zh", "family"],
                       capture_output=True, text=True)
    if not r.stdout.strip():
        sys.exit("未检测到中文字体，截图会出现方块字；"
                 "请先安装 fonts-noto-cjk / fonts-wqy-microhei")
    print(f"中文字体自检通过（{len(r.stdout.strip().splitlines())} 个族）")


def build_page(source, inject, tmp):
    html = (ASSETS / source).read_text(encoding="utf-8")
    html = html.replace('href="app.css"', f'href="file://{ASSETS / "app.css"}"')
    html = html.replace('src="app.js"', f'src="file://{ASSETS / "app.js"}"')
    head = ""
    if source == "index.html":
        head = f"<script>{RAF_SHIM}</script><script>{MOCK_API}</script>"
    html = html.replace("</head>", head + "</head>")
    if inject:
        html = html.replace("</body>", f"<script>{inject}</script></body>")
    return html


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--chrome", default=None, help="Chrome/Chromium 可执行文件路径")
    ap.add_argument("--out", default="screenshots", help="截图输出目录（相对仓库根）")
    args = ap.parse_args()

    chrome = find_chrome(args.chrome)
    check_cjk_fonts()
    out = (ROOT / args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    # 直接替换现有图片
    for old in out.glob("*.png"):
        old.unlink()

    tmp = Path(tempfile.mkdtemp(prefix="aihub-shots-"))
    profile = tmp / "profile"
    try:
        for name, source, inject, (w, h), budget in SHOTS:
            page = tmp / f"{name}.html"
            page.write_text(build_page(source, inject, tmp), encoding="utf-8")
            cmd = [
                chrome, "--headless", "--no-sandbox", "--disable-gpu",
                "--disable-dev-shm-usage", "--no-first-run", "--hide-scrollbars",
                f"--user-data-dir={profile}",
                f"--window-size={w},{h}",
                f"--virtual-time-budget={budget}",
                f"--screenshot={out / (name + '.png')}",
                f"file://{page}",
            ]
            r = subprocess.run(cmd, stdout=subprocess.DEVNULL,
                               stderr=subprocess.PIPE, timeout=120)
            target = out / (name + ".png")
            if r.returncode != 0 or not target.exists():
                sys.exit(f"截图失败: {name}\n{r.stderr.decode(errors='ignore')[-800:]}")
            print(f"  {name}.png  {target.stat().st_size // 1024} KB")
        print(f"完成：{len(SHOTS)} 张截图 → {out}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
