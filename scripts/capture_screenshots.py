#!/usr/bin/env python3
"""用无头浏览器渲染管理台所有界面并截图，输出到 screenshots/ 作为 README 素材。

与本地预览使用的渲染方式一致：把 html 里的相对资源路径改写为 file:// 绝对路径，
通过注入脚本触发 Tab / 弹窗 / 深色主题 / 移动端等状态，再用 chromium 截图。
前端检测不到后端时会自动进入演示模式，因此无需启动 Rust 服务。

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
FORM = """setTimeout(()=>document.getElementById('quickAddBtn').click(),600)"""
GALLERY = """setTimeout(()=>document.querySelector('.nav__item[data-action="components"]').click(),600)"""
DOCS = """setTimeout(()=>document.querySelector('.nav__item[data-action="docs"]').click(),600)"""

# (文件名, 源页面, 注入脚本, 窗口大小, 虚拟时间预算)
SHOTS = [
    ("overview-light",  "index.html", None,          (1440, 1400), 3500),
    ("overview-dark",   "index.html", DARK,          (1440, 1400), 3500),
    ("providers",       "index.html", TAB,           (1440, 1200), 3500),
    ("providers-dark",  "index.html", TAB + ";" + DARK, (1440, 1200), 3500),
    ("provider-form",   "index.html", FORM,          (1440, 1000), 3500),
    ("components",      "index.html", GALLERY,       (1440, 1000), 3500),
    ("docs",            "index.html", DOCS,          (1440, 1000), 3500),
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
