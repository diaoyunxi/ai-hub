/* ================================================================
   AI Hub · 管理台交互
   数据层 / 主题 / 导航 / 图表 / 拓扑动画 / 表格 / 弹窗 / 表单 / 反馈
   ================================================================ */
(() => {
  'use strict';
  const NS = 'http://www.w3.org/2000/svg';
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;' }[c]));
  const palette = ['#7c6cff', '#4d8dff', '#38bfa0', '#ff9a6c', '#ff6cb5', '#e8a13a'];

  /* ---------------- 数据层：真实 API ---------------- */
  async function api(path, options = {}) {
    try {
      const res = await fetch(path, { headers: { 'Content-Type': 'application/json' }, ...options });
      let data = null;
      try { data = await res.json(); } catch (_) { /* 非 JSON */ }
      // 会话失效 / 首次未完成设置：跳转对应页面，挂起当前调用链等待页面切换
      if (res.status === 401) { location.replace('/login'); return new Promise(() => {}); }
      if (data && data.setup_url) { location.replace(data.setup_url); return new Promise(() => {}); }
      if (!res.ok) throw new Error((data && data.error) || `HTTP ${res.status}`);
      return data || {};
    } catch (e) {
      if (e instanceof TypeError) return null; // 网络不可达 → 离线
      throw e;
    }
  }
  const post = (p, b) => api(p, { method: 'POST', body: JSON.stringify(b || {}) });
  const put = (p, b) => api(p, { method: 'PUT', body: JSON.stringify(b || {}) });
  const del = (p) => api(p, { method: 'DELETE' });

  const S = {
    providers: [], stats: null, activity: [], online: false,
    tab: 'overview', keyword: '', status: 'all', sort: 'default', sortKey: '', sortDir: 1,
    page: 1, pageSize: 5, selected: new Set(), trendRange: 30,
    topo: { mode: 'real', routes: [], balls: new Map(), ballLayer: null, playing: true, duplex: true,
      raf: 0, lastTs: 0, avg: { gateway:300, upstream:1200, response:700, writeback:250 },
      seq: 0, offline: false },
  };

  /* ---------------- 常用提供商目录（Base URL 与密钥入口按官方文档核对） ---------------- */
  const PROVIDER_CATALOG = [
    { id:'openai', name:'openai', label:'OpenAI', desc:'GPT 系列官方接口',
      base:'https://api.openai.com/v1', keyUrl:'https://platform.openai.com/api-keys', keyLabel:'API keys', color:'#10a37f' },
    { id:'deepseek', name:'deepseek', label:'DeepSeek', desc:'官方直连，无需 /v1 后缀',
      base:'https://api.deepseek.com', keyUrl:'https://platform.deepseek.com/api_keys', keyLabel:'API keys', color:'#4d6cff' },
    { id:'dashscope', name:'qwen', label:'阿里云百炼 · 通义千问', desc:'华北2（北京）OpenAI 兼容端点',
      base:'https://dashscope.aliyuncs.com/compatible-mode/v1', keyUrl:'https://bailian.console.aliyun.com/', keyLabel:'百炼控制台 · API-KEY', color:'#7c6cff' },
    { id:'moonshot', name:'moonshot', label:'Moonshot · Kimi', desc:'Kimi 开放平台 OpenAI 兼容端点',
      base:'https://api.moonshot.cn/v1', keyUrl:'https://platform.moonshot.cn/', keyLabel:'开放平台 · API Keys', color:'#38bfa0' },
    { id:'zhipu', name:'zhipu', label:'智谱 GLM', desc:'OpenAI Chat Completion 协议',
      base:'https://open.bigmodel.cn/api/paas/v4', keyUrl:'https://bigmodel.cn/usercenter/proj-mgmt/apikeys', keyLabel:'API Keys', color:'#5b8def' },
    { id:'siliconflow', name:'siliconflow', label:'硅基流动 SiliconFlow', desc:'一个 Key 接入多家开源模型',
      base:'https://api.siliconflow.cn/v1', keyUrl:'https://cloud.siliconflow.cn/', keyLabel:'API 密钥', color:'#ff9a6c' },
    { id:'volcengine', name:'ark', label:'火山方舟 · 豆包', desc:'华北区域通用 API',
      base:'https://ark.cn-beijing.volces.com/api/v3', keyUrl:'https://console.volcengine.com/ark', keyLabel:'API Key 管理', color:'#ff6cb5' },
    { id:'gemini', name:'gemini', label:'Google Gemini', desc:'OpenAI 兼容端点',
      base:'https://generativelanguage.googleapis.com/v1beta/openai', keyUrl:'https://aistudio.google.com/app/apikey', keyLabel:'API Key', color:'#e8a13a' },
  ];

  function renderCatalog() {
    const box = $('#providerCatalog'); if (!box) return;
    box.innerHTML = PROVIDER_CATALOG.map(c => `
      <div class="card glass catalog-card" data-catalog="${esc(c.id)}">
        <div class="catalog-card__head">
          <div class="catalog-card__logo" style="background:${esc(c.color)}">${esc(c.label.slice(0,1).toUpperCase())}</div>
          <div><h4>${esc(c.label)}</h4><small>${esc(c.desc)}</small></div>
        </div>
        <code class="catalog-card__base">${esc(c.base)}</code>
        <div class="catalog-card__foot">
          <a class="btn btn--ghost btn--xs" href="${esc(c.keyUrl)}" target="_blank" rel="noopener noreferrer" title="跳转到官方控制台获取 API Key">获取 API Key ↗</a>
          <button class="btn btn--primary btn--xs" data-catalog-add="${esc(c.id)}" type="button">添加</button>
        </div>
        <span class="catalog-card__key">${esc(c.keyLabel)}</span>
      </div>`).join('');
    $$('[data-catalog-add]', box).forEach(btn => btn.onclick = (e) => {
      e.stopPropagation();
      const c = PROVIDER_CATALOG.find(x => x.id === btn.dataset.catalogAdd);
      if (c) openProviderForm(null, { name:c.name, display_name:c.label, base_url:c.base });
    });
    $$('.catalog-card', box).forEach(card => card.onclick = (e) => {
      if (e.target.closest('a') || e.target.closest('button')) return;
      const c = PROVIDER_CATALOG.find(x => x.id === card.dataset.catalog);
      if (c) openProviderForm(null, { name:c.name, display_name:c.label, base_url:c.base });
    });
  }

  /* ---------------- 反馈：Toast ---------------- */
  function toast(msg, type = 'success') {
    const el = document.createElement('div');
    el.className = `toast ${type === 'error' ? 'is-error' : type === 'warn' ? 'is-warn' : ''}`;
    el.innerHTML = `<span class="toast__ico">${type === 'error' ? '!' : type === 'warn' ? '…' : '✓'}</span><span>${esc(msg)}</span><button class="toast__close" aria-label="关闭">×</button>`;
    $('#toastStack').appendChild(el);
    const kill = () => { el.classList.add('is-out'); setTimeout(() => el.remove(), 280); };
    $('.toast__close', el).onclick = kill;
    setTimeout(kill, 3800);
  }
  const offlineHint = () => toast('服务未连接：改动仅在本地生效', 'warn');
  function confirmToast(msg, onConfirm) {
    const el = document.createElement('div');
    el.className = 'toast is-warn';
    el.innerHTML = `<span class="toast__ico">…</span><span>${esc(msg)}</span><button class="btn btn--danger btn--xs" style="padding:2px 8px">确定</button><button class="toast__close" aria-label="关闭">×</button>`;
    $('#toastStack').appendChild(el);
    const kill = () => { el.classList.add('is-out'); setTimeout(() => el.remove(), 280); };
    $('.btn', el).onclick = () => { kill(); onConfirm(); };
    $('.toast__close', el).onclick = kill;
    setTimeout(kill, 6000);
  }

  /* ---------------- 主题 ---------------- */
  function initTheme() {
    const saved = localStorage.getItem('aihub-theme');
    const theme = saved || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
    document.documentElement.dataset.theme = theme;
  }
  $('#themeToggle').onclick = () => {
    const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = next;
    localStorage.setItem('aihub-theme', next);
    toast(`已切换至${next === 'dark' ? '深色' : '浅色'}模式`);
    renderCharts();
  };

  /* ---------------- Auto 模型：顺序链 / 冷却 / 命中统计 ---------------- */
  let autoState = { enabled:true, order:[], all:[], hits:{}, last:{}, cooldown:{}, limits:{}, key_limits:{} };
  let autoTimer = 0;

  async function loadAuto() {
    try { const d = await api('/api/auto'); if (d && Array.isArray(d.all)) autoState = d; }
    catch (e) { /* 服务未连接时保留已有数据 */ }
    renderAuto();
  }
  function autoLimit(alias) {
    const segs = autoState.key_limits[alias];
    if (segs && segs.length) {
      return segs.map(k => `<span class="auto-item__quota ${k.remaining === 0 || k.cooling ? 'is-full' : ''}" title="${esc(k.label)}">${esc(k.label)}${k.enabled ? ` 剩余 ${k.remaining}/${k.max} · 重置 ${k.reset_secs}s` : ' 未配置'}${k.cooling ? ` · 冷却 ${k.cooling}s` : ''}</span>`).join('');
    }
    const q = autoState.limits[alias];
    if (!q || !q.enabled) return '<span class="auto-item__quota">限流未配置</span>';
    return `<span class="auto-item__quota ${q.remaining === 0 ? 'is-full' : ''}">剩余 ${q.remaining}/${q.max} · 重置 ${q.reset_secs}s</span>`;
  }
  function autoStatus(alias) {
    const c = autoState.cooldown[alias], l = autoState.last[alias];
    if (c) return `<span class="auto-item__cool">冷却 ${c}s</span>`;
    if (!l) return '<span class="auto-item__idle">未尝试</span>';
    return `<span class="auto-item__last ${l.ok ? 'is-ok' : 'is-err'}">${l.ok ? '命中' : esc(l.reason || ('HTTP ' + l.status))} · ${esc(l.at || '')}</span>`;
  }
  function renderAuto() {
    const chain = $('#autoChain'), pool = $('#autoPool');
    if (!chain || !pool) return;
    const st = autoState;
    $('#autoEnabled').checked = !!st.enabled;
    $('#autoChainCount').textContent = `${st.order.length} 个模型`;
    chain.innerHTML = st.order.map((a, i) => `
      <div class="auto-item" draggable="true" data-alias="${esc(a)}">
        <span class="auto-item__handle" title="拖拽排序">⋮⋮</span>
        <span class="auto-item__idx">${i + 1}</span>
        <div class="auto-item__main"><code>${esc(a)}</code>
          <div class="auto-item__meta">${autoStatus(a)}${autoLimit(a)}<span class="auto-item__hits">命中 ${st.hits[a] || 0}</span></div></div>
        <button class="btn btn--ghost btn--xs" data-auto-remove="${esc(a)}" title="移出顺序链">移出</button>
      </div>`).join('');
    const rest = st.all.filter(a => !st.order.includes(a));
    pool.innerHTML = rest.map(a => `
      <div class="auto-item auto-item--pool" data-alias="${esc(a)}">
        <div class="auto-item__main"><code>${esc(a)}</code><div class="auto-item__meta">${autoStatus(a)}${autoLimit(a)}</div></div>
        <button class="btn btn--secondary btn--xs" data-auto-add="${esc(a)}">加入</button>
      </div>`).join('');
    $('#autoChainEmpty').hidden = st.order.length > 0;
    $('#autoPoolEmpty').hidden = rest.length > 0;

    $$('[data-auto-remove]', chain).forEach(b => b.onclick = () => saveAutoOrder(st.order.filter(x => x !== b.dataset.autoRemove)));
    $$('[data-auto-add]', pool).forEach(b => b.onclick = () => saveAutoOrder([...st.order, b.dataset.autoAdd]));
    $$('.auto-item[draggable]', chain).forEach(el => {
      el.addEventListener('dragstart', (e) => { el.classList.add('is-dragging'); e.dataTransfer.setData('text/plain', el.dataset.alias); e.dataTransfer.effectAllowed = 'move'; });
      el.addEventListener('dragend', () => { el.classList.remove('is-dragging'); $$('.drag-over').forEach(x => x.classList.remove('drag-over')); });
      el.addEventListener('dragover', (e) => { e.preventDefault(); el.classList.add('drag-over'); });
      el.addEventListener('dragleave', () => el.classList.remove('drag-over'));
      el.addEventListener('drop', (e) => {
        e.preventDefault(); el.classList.remove('drag-over');
        const from = e.dataTransfer.getData('text/plain'), to = el.dataset.alias;
        if (!from || from === to) return;
        const arr = st.order.slice(), a = arr.indexOf(from), b = arr.indexOf(to);
        if (a < 0 || b < 0) return;
        const [m] = arr.splice(a, 1); arr.splice(b, 0, m);
        saveAutoOrder(arr);
      });
    });
  }
  async function saveAutoOrder(order) {
    autoState.order = order; renderAuto();
    const res = await put('/api/auto', { order });
    if (res === null) { offlineHint(); return; }
    toast('顺序链已保存'); autoState.order = res.order || order; renderAuto();
  }
  $('#autoEnabled').onchange = async (e) => {
    const res = await put('/api/auto', { enabled: e.target.checked });
    if (res === null) { e.target.checked = autoState.enabled; offlineHint(); return; }
    autoState.enabled = res.enabled; toast(`auto 已${res.enabled ? '启用' : '停用'}`);
  };
  $('#autoResetBtn').onclick = async () => {
    const res = await post('/api/auto/reset');
    if (res === null) { offlineHint(); return; }
    autoState.cooldown = {}; renderAuto(); toast('冷却已重置');
  };

  /* ---------------- 导航 / 侧栏 / Tab ---------------- */
  const sidebar = $('#sidebar');
  const crumbs = { overview:'总览', providers:'提供商与模型', docs:'接口文档' };
  function closeMobileMenu() { sidebar.classList.remove('is-mobile-open'); $('#mobileScrim').classList.remove('is-open'); }
  $('#mobileMenuBtn').onclick = () => { sidebar.classList.add('is-mobile-open'); $('#mobileScrim').classList.add('is-open'); };
  $('#mobileScrim').onclick = closeMobileMenu;

  function switchSub(sub) {
    S.sub = sub;
    $$('.subnav__item').forEach(b => { const on = b.dataset.sub === sub; b.classList.toggle('is-active', on); b.setAttribute('aria-selected', String(on)); });
    $$('.sub-panel').forEach(p => p.classList.toggle('is-active', p.id === `sub-${sub}`));
    if (sub === 'add') renderCatalog();
    clearInterval(autoTimer);
    if (sub === 'auto') { loadAuto(); autoTimer = setInterval(loadAuto, 3000); }
  }
  $$('.subnav__item').forEach(b => b.onclick = () => switchSub(b.dataset.sub));
  $('#customProviderBtn').onclick = () => openProviderForm();
  $('#addProviderBtn').onclick = () => switchSub('add');
  $('#quickAddBtn').onclick = () => switchSub('add');

  function switchTab(tab) {
    S.tab = tab;
    $$('.tab').forEach(t => { const on = t.dataset.tab === tab; t.classList.toggle('is-active', on); t.setAttribute('aria-selected', String(on)); });
    $$('.tab-panel').forEach(p => p.classList.toggle('is-active', p.id === `panel-${tab}`));
    $$('.nav__item[data-nav]').forEach(n => n.classList.toggle('is-active', n.dataset.nav === tab));
    $('#crumbCurrent').textContent = crumbs[tab] || '总览';
    if (tab === 'providers' && $('#sub-add')?.classList.contains('is-active')) switchSub('added');
    if (tab === 'overview') { renderCharts(); buildTopology(); }
    closeMobileMenu();
  }
  $$('.tab').forEach(t => t.onclick = () => switchTab(t.dataset.tab));

  document.addEventListener('click', (e) => {
    // 侧栏与快捷入口统一用 data-nav 切页面
    const nav = e.target.closest('[data-nav]');
    if (nav) { switchTab(nav.dataset.nav); return; }
    const act = e.target.closest('[data-action]');
    if (!act) return;
    const a = act.dataset.action;
    if (a === 'add') openProviderForm();
    if (a) closeMobileMenu();
  });

  /* ---------------- 统计 / 图表 ---------------- */
  function renderStats() {
    const s = S.stats;
    if (!s) return;
    $('#statTotal').textContent = s.total.toLocaleString();
    $('#statSuccess').textContent = s.success;
    $('#statFailed').textContent = s.failed;
    $('#statRate').textContent = `成功率 ${s.total ? ((s.success / s.total) * 100).toFixed(1) : '—'}%`;
    $('#statProviders').textContent = s.providers_enabled;
    $('#statModels').textContent = `共 ${s.models_total} 个模型别名`;
    $('#statLatency').innerHTML = `${s.avg_latency_ms}<span class="stat-card__unit">ms</span>`;
    $('#statUptime').textContent = `运行 ${Math.max(1, Math.floor(s.uptime_secs / 60))} 分钟`;
  }
  function svg(tag, attrs = {}, text) {
    const el = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    if (text != null) el.textContent = text;
    return el;
  }
  function smoothPath(pts) {
    if (!pts.length) return '';
    let d = `M ${pts[0][0]} ${pts[0][1]}`;
    for (let i = 1; i < pts.length; i++) {
      const [x0, y0] = pts[i-1], [x1, y1] = pts[i], mx = (x0 + x1) / 2;
      d += ` C ${mx} ${y0}, ${mx} ${y1}, ${x1} ${y1}`;
    }
    return d;
  }
  function renderTrend() {
    const el = $('#trendChart'); el.innerHTML = '';
    const all = (S.stats && S.stats.series.length ? S.stats.series : []);
    const data = all.slice(-S.trendRange);
    const W = 720, H = 230, L = 38, R = 12, T = 14, B = 28;
    const max = Math.max(10, ...data.map(d => d.total)) * 1.18;
    const X = i => L + (data.length <= 1 ? 0 : i * (W - L - R) / (data.length - 1));
    const Y = v => T + (H - T - B) * (1 - v / max);
    const defs = svg('defs');
    const grad = svg('linearGradient', { id:'trendFill', x1:'0', y1:'0', x2:'0', y2:'1' });
    grad.append(svg('stop', { offset:'0%', 'stop-color':'#7c6cff', 'stop-opacity':'.34' }), svg('stop', { offset:'100%', 'stop-color':'#7c6cff', 'stop-opacity':'0' }));
    defs.append(grad); el.append(defs);
    for (let i = 0; i <= 4; i++) {
      const y = T + i * (H - T - B) / 4;
      el.append(svg('line', { class:'axis-line', x1:L, y1:y, x2:W-R, y2:y }));
      el.append(svg('text', { class:'axis-text', x:2, y:y+4 }, String(Math.round(max * (1 - i/4)))));
    }
    const pts = data.map((d,i) => [X(i), Y(d.total)]);
    const area = smoothPath(pts) + ` L ${X(data.length-1)} ${H-B} L ${X(0)} ${H-B} Z`;
    el.append(svg('path', { d:area, fill:'url(#trendFill)' }));
    el.append(svg('path', { d:smoothPath(pts), fill:'none', stroke:'#7c6cff', 'stroke-width':'2.6', 'stroke-linecap':'round' }));
    el.append(svg('path', { d:smoothPath(data.map((d,i)=>[X(i),Y(d.success)])), fill:'none', stroke:'var(--color-success)', 'stroke-width':'1.8', 'stroke-dasharray':'5 4', opacity:'.85' }));
    data.forEach((d,i) => { if (d.failed) el.append(svg('circle', { cx:X(i), cy:Y(d.total), r:'3.4', fill:'var(--color-danger)' })); });
    const step = Math.max(1, Math.ceil(data.length / 6));
    data.forEach((d,i) => { if (i % step === 0 || i === data.length-1) el.append(svg('text', { class:'axis-text', x:X(i)-14, y:H-6 }, d.minute)); });
  }
  function renderDist() {
    const el = $('#distChart'); el.innerHTML = '';
    const items = (S.stats && S.stats.by_provider.length ? S.stats.by_provider : []);
    const total = items.reduce((a,b)=>a+b.count,0) || 1;
    const C = 2 * Math.PI * 74;
    const bg = svg('circle', { cx:120, cy:120, r:74, fill:'none', stroke:'var(--color-line)', 'stroke-width':24 });
    el.append(bg);
    let acc = 0;
    items.forEach((it, i) => {
      const len = (it.count / total) * C;
      const seg = svg('circle', { cx:120, cy:120, r:74, fill:'none',
        stroke:(S.providers.find(p=>p.name===it.name)||{}).color || palette[i%palette.length],
        'stroke-width':24, 'stroke-linecap':'round',
        'stroke-dasharray':`${Math.max(0,len-4)} ${C}`, 'stroke-dashoffset':-acc,
        transform:'rotate(-90 120 120)', opacity:'.92' });
      el.append(seg); acc += len;
    });
    el.append(svg('text', { x:120, y:116, 'text-anchor':'middle', fill:'var(--color-text)', 'font-size':'26', 'font-weight':'700' }, String(total)));
    el.append(svg('text', { x:120, y:138, 'text-anchor':'middle', class:'axis-text' }, '总调用'));
    $('#distLegend').innerHTML = items.map((it,i) => {
      const c = (S.providers.find(p=>p.name===it.name)||{}).color || palette[i%palette.length];
      return `<span><i style="background:${esc(c)}"></i>${esc(it.name)} · ${Math.round(it.count/total*100)}%</span>`;
    }).join('');
  }
  const renderCharts = () => { renderStats(); renderTrend(); renderDist(); };
  $$('#trendRange .btn').forEach(b => b.onclick = () => {
    $$('#trendRange .btn').forEach(x => x.classList.remove('is-active'));
    b.classList.add('is-active'); S.trendRange = +b.dataset.range; renderTrend();
  });

  /* ---------------- 请求链路拓扑：真实/演示双模式多球 ----------------
     段模型：每条链路 = 线(wire) 与节点(node) 交替的段序列。
       - wire 段：沿真实 path 匀速，段内位置 = 进度 × 段长
       - node 段：球到节点边缘淡出、在另一端淡入，不再瞬移
     阶段：gateway(去程) → upstream(停留等响应) → response(回程) → writeback(消失)
     真实模式：一个活动请求 = 一个球，按后端各阶段真实耗时推进；
     演示模式：每秒随机 1~3 个球，随机流向已启用提供商与模型。
  */
  const STAGES = ['gateway', 'upstream', 'response', 'writeback'];
  const DEFAULT_AVG = { gateway: 300, upstream: 1200, response: 700, writeback: 250 };
  const NODE_LEN = 60;

  function buildTopology() {
    const svgEl = $('#topoSvg'); svgEl.innerHTML = '';
    cancelAnimationFrame(S.topo.raf);
    clearBalls();
    let ps = S.providers.filter(p => p.enabled).slice(0, 4);
    const W = 1000, cy = 215, appX = 210, pvX = 560, mdX = 850;
    const step = Math.min(120, 330 / Math.max(1, ps.length));
    const top = cy - step * (ps.length - 1) / 2;

    svgEl.append(svg('line', { class:'topo-entry', x1:40, y1:cy-95, x2:40, y2:cy+95 }));
    svgEl.append(svg('text', { class:'topo-node__sub', x:22, y:cy-108 }, '入口'));
    const app = svg('g', { class:'topo-node', 'data-stage':'app' });
    app.append(svg('circle', { class:'topo-app__ring', cx:appX, cy, r:40 }));
    app.append(svg('rect', { class:'topo-node__box', x:appX-30, y:cy-30, width:60, height:60, rx:18 }));
    app.append(svg('text', { class:'topo-node__text', x:appX, y:cy-2, 'text-anchor':'middle' }, 'AI'));
    app.append(svg('text', { class:'topo-node__sub', x:appX, y:cy+15, 'text-anchor':'middle' }, 'Hub'));
    svgEl.append(app);

    const routes = [];
    const wire = (d) => {
      const p = svg('path', { class:'topo-wire', d });
      svgEl.append(p);
      return p;
    };
    const nodeSeg = (node, a, b) => ({ kind:'node', node, in:a, out:b, len:NODE_LEN });

    ps.forEach((p, i) => {
      const py = top + i * step;
      const d1 = `M ${appX+40} ${cy} C ${appX+110} ${cy}, ${pvX-120} ${py}, ${pvX-72} ${py}`;
      const w1 = wire(d1);
      const g = svg('g', { class:'topo-node' });
      g.append(svg('rect', { class:'topo-node__box', x:pvX-72, y:py-21, width:144, height:42, rx:14, stroke:esc(p.color||palette[i%palette.length]) }));
      g.append(svg('text', { class:'topo-node__text', x:pvX, y:py-2, 'text-anchor':'middle' }, p.display_name || p.name));
      g.append(svg('text', { class:'topo-node__sub', x:pvX, y:py+13, 'text-anchor':'middle' }, `@${p.name}`));
      svgEl.append(g);

      const models = (p.models && p.models.length ? p.models : []).slice(0, 2);
      models.forEach((m, j) => {
        const my = py - 26 + j * 52;
        const d2 = `M ${pvX+72} ${py} C ${pvX+130} ${py}, ${mdX-120} ${my}, ${mdX-92} ${my}`;
        const w2 = wire(d2);
        const mg = svg('g', { class:'topo-node' });
        mg.append(svg('rect', { class:'topo-node__box', x:mdX-92, y:my-16, width:184, height:32, rx:11 }));
        mg.append(svg('text', { class:'topo-node__sub', x:mdX, y:my+4, 'text-anchor':'middle', style:'font-size:11px;fill:var(--color-text)' }, m.length > 26 ? m.slice(0,25)+'…' : m));
        svgEl.append(mg);
        const w0 = wire(`M 40 ${cy} L ${appX-40} ${cy}`);
        const forward = [
          { kind:'wire', path:w0, len:w0.getTotalLength() },
          nodeSeg(app, {x:appX-40,y:cy}, {x:appX+40,y:cy}),
          { kind:'wire', path:w1, len:w1.getTotalLength() },
          nodeSeg(g, {x:pvX-72,y:py}, {x:pvX+72,y:py}),
          { kind:'wire', path:w2, len:w2.getTotalLength() },
          nodeSeg(mg, {x:mdX-92,y:my}, {x:mdX,y:my}),
        ];
        const backward = forward.slice().reverse().map(s => ({ ...s, back:true }));
        routes.push({ provider:p.name, model:m, forward, backward,
          fLen:forward.reduce((a,s)=>a+s.len,0), bLen:backward.reduce((a,s)=>a+s.len,0) });
      });
    });
    S.topo.routes = routes;
    S.topo.ballLayer = svg('g', { class:'topo-balls' });
    svgEl.append(S.topo.ballLayer);
    updateTopoEmpty();
    S.topo.lastTs = 0;
    if (S.topo.playing) S.topo.raf = requestAnimationFrame(tickTopo);
  }

  function clearBalls() {
    S.topo.balls.forEach(b => b.el.remove());
    S.topo.balls.clear();
  }

  function routeFor(provider, model) {
    return S.topo.routes.find(r => r.provider === provider && r.model === model) || null;
  }

  function makeBall(route, opts = {}) {
    const el = svg('circle', { class:'topo-dot', cx:40, cy:215, r:6 });
    S.topo.ballLayer.append(el);
    return {
      el, route, stage:'gateway', u:0, target:0,
      demo:!!opts.demo, demoMs:null, demoStart:0,
      avg:opts.avg || S.topo.avg,
      catchup:null, pendingStage:null,
      failed:false, done:false, fade:1, fadeMs:1200,
      durations:null, lastStage:null,
    };
  }

  /// 段内位置：wire 匀速；node 段淡出淡入（前半停在入口淡出，后半在出口淡入）
  function segPoint(seg, t) {
    if (seg.kind === 'wire') {
      const p = seg.path.getPointAtLength((seg.back ? 1 - t : t) * seg.len);
      return { x:p.x, y:p.y, opacity:1, node:null };
    }
    const a = seg.back ? seg.out : seg.in;
    const b = seg.back ? seg.in : seg.out;
    const pos = t < 0.5 ? a : b;
    return { x:pos.x, y:pos.y, opacity:Math.abs(1 - 2*t), node:seg.node };
  }

  /// 阶段内归一化进度 u → 具体段上的位置；段真实、段内匀速
  function ballVisual(ball, u, stage) {
    const r = ball.route;
    let segs = null, total = 0;
    if (stage === 'gateway') { segs = r.forward; total = r.fLen; }
    else if (stage === 'response') { segs = r.backward; total = r.bLen; }
    else if (stage === 'upstream') {
      const last = r.forward[r.forward.length - 1];
      return segPoint(last, 1); // 停在模型节点，直到收到返回
    }
    else { // writeback：回到入口后淡出
      return { x:40, y:215, opacity:1, node:null };
    }
    let d = Math.max(0, Math.min(1, u)) * total;
    for (const s of segs) {
      if (d <= s.len || s === segs[segs.length-1]) {
        return segPoint(s, Math.min(1, d / s.len));
      }
      d -= s.len;
    }
    return { x:40, y:215, opacity:1, node:null };
  }

  function avgOf(ball, stage) {
    return Math.max(80, (ball.avg && ball.avg[stage]) || DEFAULT_AVG[stage] || 300);
  }

  /// 阶段切换：必须接上，快速移动完成剩余段，速度由快逐渐变慢回正常
  function startCatchup(ball, nextStage) {
    if (ball.catchup || ball.failed || ball.done) return;
    if (ball.u >= 0.999) { enterStage(ball, nextStage); return; }
    ball.catchup = { t:0, dur:520 };
    ball.pendingStage = nextStage;
  }
  function enterStage(ball, stage) {
    ball.stage = stage; ball.u = 0; ball.target = 0;
    ball.catchup = null; ball.pendingStage = null;
    if (ball.demo) {
      const base = { gateway:1200, upstream:1000 + Math.random()*1000, response:1200, writeback:220 };
      ball.demoMs = base[stage]; ball.demoStart = performance.now();
      ball.target = 1; // 演示球自动走完该阶段
    }
  }
  function markFailed(ball) {
    if (ball.failed || ball.done) return;
    ball.failed = true; ball.fadeMs = 1200;
    ball.el.classList.add('is-failed');
  }
  function markDone(ball) {
    if (ball.failed || ball.done) return;
    ball.done = true; ball.fadeMs = 420;
    ball.el.classList.add('is-done');
  }

  function tickTopo(ts) {
    const T = S.topo;
    if (!T.playing) { T.raf = requestAnimationFrame(tickTopo); T.lastTs = ts; return; }
    const dt = T.lastTs ? Math.min(80, ts - T.lastTs) : 16;
    T.lastTs = ts;
    const lit = new Set();

    T.balls.forEach((b, id) => {
      const stage = b.stage;
      const normal = b.demo ? 1000 / (b.demoMs || 1200) : 1000 / avgOf(b, stage);

      // 阶段切换补完：初速快，逐渐变慢回正常速度；到位后接上下一阶段
      if (b.catchup) {
        b.catchup.t += dt;
        const k = Math.max(0, 1 - b.catchup.t / b.catchup.dur);
        const speed = normal * (1 + 2.5 * k);
        b.u = Math.min(1, b.u + speed * dt / 1000);
        if (b.u >= 1) {
          const next = b.pendingStage;
          b.catchup = null; b.pendingStage = null;
          enterStage(b, next);
        }
      } else if (!b.failed && !b.done) {
        let extra = 1;
        if (b.demo) {
          // 演示：按模拟阶段耗时推进；到 1 自动接上下一阶段
          b.u = Math.min(1, b.u + normal * dt / 1000);
          if (b.u >= 1) {
            const i = STAGES.indexOf(b.stage);
            let next = STAGES[i+1];
            if (!T.duplex && b.stage === 'upstream') next = 'writeback';
            if (next) enterStage(b, next);
            else markDone(b);
          }
        } else {
          // 真实：按后端阶段耗时 / 历史平均耗时推进（按真实耗时）
          b.u = Math.min(b.target, b.u + normal * dt / 1000);
        }
      } else {
        // 失败/完成：继续沿当前段移动，速度由正常逐渐变慢，同时淡化
        b.fade = Math.max(0, b.fade - dt / b.fadeMs);
        const slow = Math.max(0, 1 - (1 - b.fade));
        b.u = Math.min(1, b.u + normal * slow * dt / 1000);
      }
      const v = ballVisual(b, b.u, b.stage);
      b.el.setAttribute('cx', v.x); b.el.setAttribute('cy', v.y);
      b.el.style.opacity = (v.opacity * b.fade).toFixed(3);
      b.el.classList.toggle('topo-dot--response', b.stage === 'response' || b.stage === 'writeback');
      if (v.node) lit.add(v.node);
      if (b.fade <= 0 && (b.failed || b.done)) { b.el.remove(); T.balls.delete(id); }
    });

    // 节点亮起：有球正在穿越或停留的节点
    $$('.topo-node').forEach(n => n.classList.toggle('is-lit', lit.has(n)));
    T.raf = requestAnimationFrame(tickTopo);
  }

  /// 真实模式：轮询活动请求，球数 = 正在处理的请求数
  async function pollActive() {
    if (S.topo.mode !== 'real') return;
    const d = await api('/api/requests/active');
    if (!d) { S.topo.offline = true; updateTopoEmpty(); return; }
    S.topo.offline = false;
    if (d.avg_ms) S.topo.avg = d.avg_ms;
    const seen = new Set();
    (d.data || []).forEach(v => {
      seen.add(v.id);
      const target = Math.max(0, Math.min(1, v.phase_ms / Math.max(80, (S.topo.avg && S.topo.avg[v.phase]) || 300)));
      let b = S.topo.balls.get(v.id);
      if (!b) {
        const r = routeFor(v.provider, v.origin_model);
        if (!r) return; // 拓扑未覆盖该模型（超过展示上限）
        b = makeBall(r, { avg:S.topo.avg });
        // 首次出现时直接落在真实阶段对应的段上，保持「段真实」
        b.stage = v.phase; b.u = target;
        S.topo.balls.set(v.id, b);
      }
      b.avg = S.topo.avg;
      b.durations = v.durations_ms;
      b.target = target;
      if (v.failed) markFailed(b);
      else if (v.done) markDone(b);
      if (v.phase !== b.stage && !b.catchup && !b.failed && !b.done) startCatchup(b, v.phase);
    });
    S.topo.balls.forEach((b, id) => {
      if (!seen.has(id) && !b.demo && !b.failed && !b.done) markFailed(b);
    });
    updateTopoEmpty();
  }

  /// 演示模式：每秒随机 1~3 个球，各自随机流向一个提供商与模型
  function demoSpawn() {
    const T = S.topo;
    if (T.mode !== 'demo' || !T.playing || !T.routes.length) return;
    const n = 1 + Math.floor(Math.random() * 3);
    for (let i = 0; i < n && T.balls.size < 40; i++) {
      const r = T.routes[Math.floor(Math.random() * T.routes.length)];
      const b = makeBall(r, { demo:true });
      b.demoMs = 1200; b.demoStart = performance.now(); b.target = 1;
      T.balls.set(`demo-${++T.seq}`, b);
    }
  }

  function updateTopoEmpty() {
    const el = $('#topoEmpty'); if (!el) return;
    let msg = '';
    if (!S.topo.routes.length) msg = '无可用提供商，请先在「提供商与模型」页添加并启用';
    else if (S.topo.mode === 'real' && S.topo.offline) msg = '服务未连接，真实模式暂不可用；可切换到「演示」查看链路示意';
    el.hidden = !msg;
    el.textContent = msg;
    const hint = $('#topoHint');
    if (hint) hint.textContent = S.topo.mode === 'real'
      ? '真实模式：按各阶段真实耗时推进，一球一请求'
      : '演示模式：每秒随机 1~3 个请求，速度与真实传输速度无关，仅作示例';
  }

  function setTopoMode(mode) {
    const T = S.topo;
    if (T.mode === mode) return;
    T.mode = mode;
    $$('#topoModeGroup .btn').forEach(b => b.classList.toggle('is-active', b.dataset.mode === mode));
    clearBalls();
    T.offline = false;
    if (mode === 'real') pollActive();
    updateTopoEmpty();
  }

  $$('#topoModeGroup .btn').forEach(b => b.onclick = () => setTopoMode(b.dataset.mode));
  $('#topoPlay').onclick = () => {
    S.topo.playing = !S.topo.playing;
    $('#topoPlay').textContent = S.topo.playing ? '暂停' : '播放';
    $('#topoPlay').classList.toggle('is-active', !S.topo.playing);
  };
  $('#topoDuplex').onclick = () => {
    S.topo.duplex = !S.topo.duplex;
    $('#topoDuplex').classList.toggle('is-active', S.topo.duplex);
    toast(S.topo.duplex ? '双向示意：请求 → 响应（仅演示模式）' : '单向示意：仅请求方向（仅演示模式）');
  };

  /* ---------------- 最近活动 ---------------- */
  function renderActivity() {
    const list = S.activity;
    $('#activityEmpty').hidden = list.length > 0;
    $('#activityList').innerHTML = list.slice(0, 12).map(a => `
      <div class="activity-item">
        <div class="activity-item__ico ${a.ok ? '' : 'is-err'}">${a.ok ? '↗' : '!'}</div>
        <div class="activity-item__main"><strong>${esc(a.model)}</strong><small>${esc(a.provider)} · ${a.stream ? 'SSE 流式' : '普通请求'} · HTTP ${a.status}</small></div>
        <div class="activity-item__meta">${esc(a.time)}<br>${a.latency_ms} ms</div>
      </div>`).join('');
  }
  $('#refreshActivity').onclick = async () => { await loadLive(); renderActivity(); toast('活动已刷新'); };

  /* ---------------- 弹窗系统：标题/内容/宽度/全屏/自定义按钮/拖拽/异步关闭 ---------------- */
  const M = { opts:null, pending:false, drag:null };
  function openModal(opts) {
    M.opts = { maskClosable:true, buttons:[], width:null, fullscreen:false, ...opts };
    M.pending = false;
    $('#modalTitle').textContent = M.opts.title || '';
    $('#modalSubtitle').textContent = M.opts.subtitle || '';
    $('#modalSubtitle').hidden = !M.opts.subtitle;
    const body = $('#modalBody');
    body.innerHTML = '';
    if (typeof M.opts.content === 'string') body.innerHTML = M.opts.content;
    else if (M.opts.content instanceof Node) body.appendChild(M.opts.content);
    const modal = $('#modal');
    modal.style.width = M.opts.width ? (typeof M.opts.width === 'number' ? `${M.opts.width}px` : M.opts.width) : '';
    modal.classList.toggle('is-fullscreen', !!M.opts.fullscreen);
    modal.style.transform = '';
    const foot = $('#modalFoot'); foot.innerHTML = '';
    (M.opts.buttons || []).forEach(b => {
      const btn = document.createElement('button');
      btn.className = `btn ${b.variant || 'btn--secondary'}`;
      btn.innerHTML = b.label;
      btn.onclick = async () => {
        if (b.onClick) {
          if (b.loading !== false) { btn.classList.add('is-loading'); btn.disabled = true; btn.innerHTML = '<span class="spinner"></span> 处理中…'; }
          try { await b.onClick(btn); }
          finally { btn.classList.remove('is-loading'); btn.disabled = false; btn.innerHTML = b.label; }
        } else closeModal(true);
      };
      foot.appendChild(btn);
    });
    const ov = $('#modalOverlay');
    ov.hidden = false; ov.classList.remove('is-closing'); ov.classList.add('is-open');
    setTimeout(() => { const f = $('.field input, #modalBody input, #modalBody textarea', ov); if (f && opts.autofocus !== false) f.focus(); }, 120);
  }
  async function closeModal(force = false) {
    if (M.pending) {
      if (!force) {
        confirmToast('异步任务尚未完成，确认强制关闭？', () => { M.pending = false; doClose(); });
        return;
      }
      M.pending = false;
    }
    if (M.opts && typeof M.opts.onClose === 'function') {
      try {
        const r = M.opts.onClose();
        if (r && typeof r.then === 'function') {
          M.pending = true;
          const cb = $('#modalClose'); cb.classList.add('is-loading'); cb.disabled = true; cb.innerHTML = '<span class="spinner"></span>';
          await r;
          cb.classList.remove('is-loading'); cb.disabled = false;
          cb.innerHTML = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 6l12 12M18 6L6 18"/></svg>';
          M.pending = false;
        }
      } catch (e) { /* 忽略关闭钩子的异常 */ }
    }
    doClose();
  }
  function doClose() {
    const ov = $('#modalOverlay');
    ov.classList.remove('is-open'); ov.classList.add('is-closing');
    setTimeout(() => { ov.hidden = true; ov.classList.remove('is-closing'); $('#modalBody').innerHTML = ''; $('#modalFoot').innerHTML = ''; M.opts = null; }, 280);
  }
  $('#modalClose').onclick = () => closeModal();
  $('#modalOverlay').addEventListener('mousedown', (e) => { if (e.target === $('#modalOverlay') && M.opts?.maskClosable) closeModal(); });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      if (!$('#modalOverlay').hidden) { closeModal(); return; }
      $$('.dropdown.is-open').forEach(d => d.classList.remove('is-open'));
      closeMobileMenu();
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); $('#globalSearchInput').focus(); }
  });
  // 弹窗拖拽
  $('#modalHead').addEventListener('pointerdown', (e) => {
    if (e.target.closest('button')) return;
    const modal = $('#modal');
    M.drag = { x:e.clientX, y:e.clientY, dx:0, dy:0 };
    modal.classList.add('is-dragging');
    $('#modalHead').setPointerCapture(e.pointerId);
  });
  $('#modalHead').addEventListener('pointermove', (e) => {
    if (!M.drag) return;
    M.drag.dx = e.clientX - M.drag.x; M.drag.dy = e.clientY - M.drag.y;
    $('#modal').style.transform = `translate(${M.drag.dx}px, ${M.drag.dy}px)`;
  });
  const endDrag = () => { M.drag = null; $('#modal').classList.remove('is-dragging'); };
  $('#modalHead').addEventListener('pointerup', endDrag);
  $('#modalHead').addEventListener('pointercancel', endDrag);

  /* ---------------- 强调色：色相环 + 预设点 + 可展开 HSV ---------------- */
  const COLOR_PRESETS = ['#7c6cff', '#4d8dff', '#38bfa0', '#ff9a6c', '#ff6cb5', '#e8a13a'];
  const COLOR_S = 0.72, COLOR_V = 0.94; // 色环默认饱和度 / 明度，保证明暗主题下协调
  let colorPicker = { hex:'#7c6cff', hue:0, s:COLOR_S, v:COLOR_V, expanded:false, presets:[], custom:false };

  function hsvToHex(h, s, v) {
    const c = v * s, x = c * (1 - Math.abs((h / 60) % 2 - 1)), m = v - c;
    let r = 0, g = 0, b = 0;
    if (h < 60) [r, g, b] = [c, x, 0];
    else if (h < 120) [r, g, b] = [x, c, 0];
    else if (h < 180) [r, g, b] = [0, c, x];
    else if (h < 240) [r, g, b] = [0, x, c];
    else if (h < 300) [r, g, b] = [x, 0, c];
    else [r, g, b] = [c, 0, x];
    const hex = (n) => Math.round((n + m) * 255).toString(16).padStart(2, '0');
    return `#${hex(r)}${hex(g)}${hex(b)}`;
  }
  function hexToHsv(hex) {
    const m = /^#?([0-9a-f]{6})$/i.exec(String(hex || '').trim());
    if (!m) return null;
    const n = parseInt(m[1], 16);
    const r = (n >> 16 & 255) / 255, g = (n >> 8 & 255) / 255, b = (n & 255) / 255;
    const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
    let h = 0;
    if (d) {
      if (max === r) h = 60 * (((g - b) / d) % 6);
      else if (max === g) h = 60 * ((b - r) / d + 2);
      else h = 60 * ((r - g) / d + 4);
    }
    if (h < 0) h += 360;
    return { h, s: max ? d / max : 0, v: max };
  }
  function setColorUI() {
    const c = colorPicker, hex = c.hex;
    const rad = (c.hue - 90) * Math.PI / 180;
    const ptr = $('#colorPointer');
    if (ptr) { ptr.style.left = `${50 + 42 * Math.cos(rad)}%`; ptr.style.top = `${50 + 42 * Math.sin(rad)}%`; }
    const hole = $('#colorHole'); if (hole) hole.style.background = hex;
    const prev = $('#colorPreview'); if (prev) prev.style.background = hex;
    const code = $('#colorHex'); if (code) code.textContent = hex;
    const wheel = $('#colorWheel'); if (wheel) wheel.setAttribute('aria-valuenow', String(Math.round(c.hue)));
    const hue = $('#colorHue'), sat = $('#colorSat'), val = $('#colorVal');
    if (hue) hue.value = Math.round(c.hue);
    if (sat) sat.value = Math.round(c.s * 100);
    if (val) val.value = Math.round(c.v * 100);
    $$('#colorPresets .color-preset').forEach(b =>
      b.classList.toggle('is-active', colorPicker.presets[+b.dataset.ci]?.hex.toLowerCase() === hex.toLowerCase()));
  }
  function renderColorPresets() {
    const el = $('#colorPresets'); if (!el) return;
    el.innerHTML = colorPicker.presets.map((c, i) =>
      `<button type="button" class="color-preset" data-ci="${i}" style="--sw:${esc(c.hex)}" title="${esc(c.hex)}${c.custom ? ' · 当前配置' : ''}" aria-label="选择颜色 ${esc(c.hex)}"></button>`).join('');
    $$('#colorPresets .color-preset').forEach(b => b.onclick = () => {
      const c = colorPicker.presets[+b.dataset.ci];
      colorPicker.custom = !!c.custom;
      colorPicker.hex = c.hex;
      const hsv = hexToHsv(c.hex);
      if (hsv) { colorPicker.hue = hsv.h; colorPicker.s = hsv.s; colorPicker.v = hsv.v; }
      dirty = true; setColorUI();
    });
    setColorUI();
  }
  /// 默认模式：纯色相环（S/V 固定）；展开精细调整后按当前 S/V 生成
  function applyHue(h) {
    const c = colorPicker;
    c.hue = (h + 360) % 360;
    c.custom = false;
    c.s = c.expanded ? c.s : COLOR_S;
    c.v = c.expanded ? c.v : COLOR_V;
    c.hex = hsvToHex(c.hue, c.s, c.v);
    dirty = true; setColorUI();
  }
  function wheelFromEvent(e) {
    const w = $('#colorWheel'); if (!w) return;
    const r = w.getBoundingClientRect();
    const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height / 2);
    applyHue(Math.atan2(dy, dx) * 180 / Math.PI + 90);
  }
  function initColorPicker(p) {
    const presets = COLOR_PRESETS.map(hex => ({ hex, custom:false }));
    const old = (p && p.color || '').trim();
    // 旧配置里的自定义 HEX 收进预设点，不重选就原样写回
    if (old && !presets.some(x => x.hex.toLowerCase() === old.toLowerCase())) presets.push({ hex:old, custom:true });
    const hex = old || COLOR_PRESETS[0], hsv = hexToHsv(hex);
    colorPicker = { hex, hue: hsv ? hsv.h : 0, s: hsv ? hsv.s : COLOR_S, v: hsv ? hsv.v : COLOR_V,
      expanded:true, presets, custom: presets.some(x => x.custom && x.hex === old) };
    renderColorPresets();
    const wheel = $('#colorWheel'); let dragging = false;
    wheel.addEventListener('pointerdown', (e) => {
      dragging = true; wheel.setPointerCapture(e.pointerId); wheel.focus(); wheelFromEvent(e); e.preventDefault();
    });
    wheel.addEventListener('pointermove', (e) => { if (dragging) wheelFromEvent(e); });
    const stop = () => { dragging = false; };
    wheel.addEventListener('pointerup', stop); wheel.addEventListener('pointercancel', stop);
    wheel.addEventListener('keydown', (e) => {
      const d = e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? -5 : e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 5 : 0;
      if (d) { e.preventDefault(); applyHue(colorPicker.hue + d); }
    });
    $('#colorExpand').onclick = () => {
      colorPicker.expanded = !colorPicker.expanded;
      $('#colorAdvanced').hidden = !colorPicker.expanded;
      $('#colorExpand').textContent = colorPicker.expanded ? '收起属性滑块 ▴' : '展开属性滑块 ▾';
      $('#colorExpand').classList.toggle('is-active', colorPicker.expanded);
    };
    const sv = (key, val) => { colorPicker[key] = +val / 100; colorPicker.custom = false;
      colorPicker.hex = hsvToHex(colorPicker.hue, colorPicker.s, colorPicker.v);
      dirty = true; setColorUI(); };
    $('#colorHue').oninput = (e) => applyHue(+e.target.value);
    $('#colorSat').oninput = (e) => sv('s', e.target.value);
    $('#colorVal').oninput = (e) => sv('v', e.target.value);
  }

  /* ---------------- 表单：实时验证 / 提交加载 / 错误处理 ---------------- */
  // 模型选择器状态：items 为当前列表，fetched 表示已成功拉取过上游列表
  let modelPicker = { items: [], initial: [], fetched: false, limitOpen: '' };
  let dirty = false;

  function setModelHint(msg, kind) {
    const h = $('#modelHint'); if (!h) return;
    h.textContent = msg; h.classList.toggle('is-error', kind === 'error');
  }
  function updateModelCount() {
    const el = $('#modelCount'); if (!el) return;
    const on = modelPicker.items.filter(x => x.checked).length;
    el.textContent = `${modelPicker.fetched ? '上游' : '已加入'} ${modelPicker.items.length} 个 · 已选 ${on} 个`;
  }
  /* ---- 限流规则编辑器（时间窗口；窗口类型与计量维度可配置） ---- */
  function limitSummary(r) {
    if (!r || !r.enabled) return '未配置';
    const sc = r.scope === 'per_key' ? '单Key' : '整体';
    return `${r.window_secs}s · ${r.window_kind === 'fixed' ? '固定' : '滑动'} · ${r.metric === 'tokens' ? 'Token' : '请求'} ≤ ${r.max_requests} · ${sc}`;
  }
  function limitEditorHTML(id, r, kind) {
    const on = !!(r && r.enabled);
    const w = r ? (r.window_secs || 60) : 60, m = r ? (r.max_requests || 10) : 10;
    const wk = r && r.window_kind || 'sliding', mt = r && r.metric || 'requests', sc = r && r.scope || 'shared';
    return `<div class="limit-editor" data-limit-kind="${kind}" data-limit-id="${esc(id)}">
      <label class="switch"><input type="checkbox" data-limit-enabled ${on ? 'checked' : ''} /><span class="switch__track"></span><span>${kind === 'provider' ? '启用提供商级默认规则' : '单独覆盖（优先于提供商级）'}</span></label>
      <div class="limit-editor__row">
        <label class="field field--inline"><span class="field__label">窗口（秒）</span><input type="number" min="1" max="86400" data-limit-window value="${w}" /></label>
        <label class="field field--inline"><span class="field__label">上限</span><input type="number" min="1" max="1000000" data-limit-max value="${m}" /></label>
        <label class="field field--inline"><span class="field__label">窗口类型</span><select data-limit-window-kind>
          <option value="sliding" ${wk === 'sliding' ? 'selected' : ''}>滑动</option><option value="fixed" ${wk === 'fixed' ? 'selected' : ''}>固定</option></select></label>
        <label class="field field--inline"><span class="field__label">计量</span><select data-limit-metric>
          <option value="requests" ${mt === 'requests' ? 'selected' : ''}>请求数</option><option value="tokens" ${mt === 'tokens' ? 'selected' : ''}>Token</option></select></label>
        <label class="field field--inline"><span class="field__label">作用域</span><select data-limit-scope title="单 Key 分别计：每个 API Key 各自一个窗口，可自动跳过受限的 Key">
          <option value="shared" ${sc === 'shared' ? 'selected' : ''}>整体共享</option><option value="per_key" ${sc === 'per_key' ? 'selected' : ''}>单 Key 分别计</option></select></label>
        ${kind === 'model' ? '<button class="btn btn--ghost btn--xs" type="button" data-limit-clear>清除覆盖</button>' : ''}
      </div>
      <span class="field__help" data-limit-hint></span>
    </div>`;
  }
  function readLimitEditor(el) {
    if (!el) return { rule: null, ok: true };
    const num = (sel) => Number(el.querySelector(sel)?.value || 0);
    const on = !!el.querySelector('[data-limit-enabled]')?.checked;
    const w = num('[data-limit-window]'), m = num('[data-limit-max]');
    const rule = { kind:'time', enabled:on, window_secs:w, max_requests:m,
      window_kind: el.querySelector('[data-limit-window-kind]')?.value || 'sliding',
      metric: el.querySelector('[data-limit-metric]')?.value || 'requests',
      scope: el.querySelector('[data-limit-scope]')?.value || 'shared' };
    const ok = !on || (w >= 1 && w <= 86400 && m >= 1 && m <= 1000000);
    const hint = el.querySelector('[data-limit-hint]');
    if (hint) { hint.textContent = ok ? (on ? limitSummary(rule) : '未启用') : '窗口 1~86400 秒、上限 1~1000000'; hint.classList.toggle('is-error', !ok); }
    return { rule, ok };
  }
  function bindLimitEditor(el, onChange) {
    $$(el + ' input, ' + el + ' select').forEach(x => x.addEventListener('input', () => { readLimitEditor($(el)); dirty = true; if (onChange) onChange(); }));
    readLimitEditor($(el));
  }
  function renderModels() {
    const list = $('#modelList'); if (!list) return;
    const kw = ($('#modelFilter')?.value || '').trim().toLowerCase();
    const shown = modelPicker.items.filter(x => !kw || x.id.toLowerCase().includes(kw));
    list.innerHTML = shown.length
      ? shown.map(x => `<div class="model-opt ${x.checked ? 'is-on' : ''}" data-model-row="${esc(x.id)}">
          <div class="model-opt__main"><label><input type="checkbox" data-model="${esc(x.id)}" ${x.checked ? 'checked' : ''} /><span>${esc(x.id)}</span></label>
            <button class="btn btn--ghost btn--xs model-opt__limit" type="button" data-model-limit="${esc(x.id)}" title="配置该模型的时间限流">限流${x.limit && x.limit.enabled ? ' · ' + esc(limitSummary(x.limit)) : ''}</button></div>
          ${modelPicker.limitOpen === x.id ? `<div class="model-opt__editor">${limitEditorHTML(x.id, x.limit, 'model')}</div>` : ''}
        </div>`).join('')
      : `<div class="model-picker__none">${kw ? '没有匹配的模型' : '上游未返回任何模型，可稍后刷新'}</div>`;
    $$('#modelList input[data-model]').forEach(el => el.onchange = () => {
      const it = modelPicker.items.find(x => x.id === el.dataset.model);
      if (it) it.checked = el.checked;
      el.closest('.model-opt').classList.toggle('is-on', el.checked);
      updateModelCount();
      dirty = true;
    });
    $$('[data-model-limit]', list).forEach(b => b.onclick = () => {
      modelPicker.limitOpen = modelPicker.limitOpen === b.dataset.modelLimit ? '' : b.dataset.modelLimit;
      renderModels();
    });
    $$('.model-opt__editor .limit-editor', list).forEach(ed => {
      const id = ed.dataset.limitId;
      const it = modelPicker.items.find(x => x.id === id);
      const sync = () => {
        if (!it) return;
        const { rule, ok } = readLimitEditor(ed);
        if (ok) { it.limit = rule.enabled ? rule : null; dirty = true; }
        const btn = $(`[data-model-limit="${CSS.escape(id)}"]`, list);
        if (btn) btn.textContent = `限流${it.limit && it.limit.enabled ? ' · ' + limitSummary(it.limit) : ''}`;
      };
      $$('input, select', ed).forEach(el => el.addEventListener('input', sync));
      const clear = $('[data-limit-clear]', ed);
      if (clear) clear.onclick = () => { if (it) { it.limit = null; dirty = true; }
        modelPicker.limitOpen = ''; renderModels(); };
      readLimitEditor(ed);
    });
    $('#modelTools').hidden = modelPicker.items.length === 0;
    updateModelCount();
  }
  async function doFetchModels(p, btn) {
    const base = $('#fBase').value.trim();
    if (!/^https?:\/\//.test(base)) { setModelHint('请先填写合法的 Base URL，再获取模型', 'error'); return; }
    const key = $('#fKey').value;
    btn.classList.add('is-loading'); btn.disabled = true;
    setModelHint('正在连接上游 /models …');
    let d;
    try {
      // 新增或表单里填了新密钥 → 临时凭据接口；编辑且密钥留空 → 已保存凭据接口
      d = (!p || key.trim())
        ? await post('/api/providers/fetch-models', { base_url: base, api_key: key })
        : await api(`/api/providers/${encodeURIComponent(p.id)}/models`);
    } catch (e) {
      d = null; setModelHint(`拉取失败：${e.message || '上游不可用'}`, 'error');
    }
    btn.classList.remove('is-loading'); btn.disabled = false;
    if (!d) { setModelHint('拉取失败：服务未连接或上游不可用；可先保存后到表格点「刷新模型」', 'error'); return; }
    const ids = d.data || [];
    const prev = new Set(modelPicker.items.filter(x => x.checked).map(x => x.id));
    // 以上游列表为准：上游已下线的自动移除，上游新增的默认不勾选，原先加入的保持勾选
    const prevLimits = new Map(modelPicker.items.map(x => [x.id, x.limit]));
    modelPicker.items = ids.map(id => ({ id, checked: prev.has(id), limit: prevLimits.get(id) || null }));
    modelPicker.limitOpen = '';
    modelPicker.fetched = true;
    $('#modelFilter').value = '';
    setModelHint(ids.length
      ? `已从上游获取 ${ids.length} 个模型，勾选需要加入的；未勾选的不会写入配置。`
      : '上游未返回模型，可直接保存 0 个模型，稍后再刷新。');
    renderModels();
  }

  function providerFormHTML(p, prefill = null) {
    const v = (k, d='') => esc(prefill && prefill[k] != null ? prefill[k] : (p && p[k] != null ? p[k] : d));
    return `
      <div class="form-grid">
        <div class="field" data-field="name"><label class="field__label" for="fName">前缀名 <span class="required">*</span></label>
          <input id="fName" type="text" value="${v('name')}" placeholder="例如 qwen" ${p ? 'data-edit="1"' : ''} />
          <span class="field__help">用于生成模型别名 @前缀名/原模型名</span><span class="field__error"></span></div>
        <div class="field" data-field="display_name"><label class="field__label" for="fDisplay">自定义标签</label>
          <input id="fDisplay" type="text" value="${v('display_name')}" placeholder="展示名称" /><span class="field__help">仅影响界面显示</span></div>
        <div class="field span-2" data-field="base_url"><label class="field__label" for="fBase">Base URL <span class="required">*</span></label>
          <input id="fBase" type="url" value="${v('base_url','https://api.example.com/v1')}" placeholder="https://api.example.com/v1" />
          <span class="field__help">OpenAI 兼容端点，网关会追加 /chat/completions 与 /models</span><span class="field__error"></span></div>
        <div class="field" data-field="api_key"><label class="field__label" for="fKey">API Key <span class="field__label-note">可填多个，一行一个或用逗号分隔</span></label>
          <textarea id="fKey" class="key-input" rows="2" placeholder="${p && p.key_hints && p.key_hints.length ? '留空则保持原有 '+p.key_hints.length+' 个密钥（'+esc(p.key_hints.join(' / '))+'）' : 'sk-… ，每行一个可填多个'}"></textarea>
          <span class="field__help">留空不修改；启用「单 Key 分别计」后超限会自动跳到下一个 Key，密钥仅存于服务端 config.toml</span></div>
        <div class="field" data-field="color"><label class="field__label">强调色</label>
          <div class="color-picker">
            <div class="color-picker__main">
              <div class="color-wheel" id="colorWheel" role="slider" tabindex="0" aria-label="色相环" aria-valuemin="0" aria-valuemax="359" aria-valuenow="0">
                <div class="color-wheel__hole" id="colorHole"></div>
                <div class="color-wheel__pointer" id="colorPointer"></div>
              </div>
              <div class="color-picker__side">
                <div class="color-preview" id="colorPreview"></div>
                <code class="color-hex" id="colorHex"></code>
                <button class="btn btn--ghost btn--xs is-active" id="colorExpand" type="button">收起属性滑块 ▴</button>
              </div>
            </div>
            <div class="color-picker__advanced" id="colorAdvanced">
              <label class="color-slider"><span>色相</span><input type="range" id="colorHue" min="0" max="359" aria-label="色相" /></label>
              <label class="color-slider"><span>饱和度</span><input type="range" id="colorSat" min="0" max="100" aria-label="饱和度" /></label>
              <label class="color-slider"><span>亮度</span><input type="range" id="colorVal" min="0" max="100" aria-label="亮度" /></label>
            </div>
            <div class="color-picker__presets" id="colorPresets"></div>
            <span class="field__help">点击或拖动色环取色相，预设点一键选用；拓扑节点、表格图标与标识使用</span>
          </div></div>
        <div class="field span-2" data-field="models"><label class="field__label">模型 <span class="field__label-note">从上游接口获取并勾选加入 · 允许 0 个</span></label>
          <div class="model-picker">
            <div class="model-picker__bar">
              <button class="btn btn--secondary btn--sm" id="fetchModelsBtn" type="button">从上游获取模型</button>
              <span class="model-picker__count" id="modelCount">已加入 0 个</span>
            </div>
            <div class="model-picker__tools" id="modelTools" hidden>
              <div class="search-box"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/></svg>
                <input type="search" id="modelFilter" placeholder="过滤模型名…" aria-label="过滤模型" /></div>
              <button class="btn btn--ghost btn--xs" id="modelSelectAll" type="button">全选</button>
              <button class="btn btn--ghost btn--xs" id="modelInvert" type="button">反选</button>
              <button class="btn btn--ghost btn--xs" id="modelClear" type="button">清空</button>
            </div>
            <div class="model-picker__list" id="modelList"></div>
            <div class="model-picker__hint" id="modelHint">填好 Base URL 与 API Key 后点「从上游获取模型」，只勾选需要加入的模型；不拉取时保留原有模型，也可以 0 个模型直接保存。</div>
          </div>
          <span class="field__error"></span></div>
        <div class="field span-2" data-field="limit"><label class="field__label">限流规则 · 时间窗口 <span class="field__label-note">为 Auto 顺序链提供预判数据</span></label>
          <div id="providerLimit"></div><span class="field__error"></span></div>
        <div class="field" data-field="timeout_secs"><label class="field__label" for="fTimeout">超时（秒）</label>
          <input id="fTimeout" type="number" min="1" max="3600" value="${v('timeout_secs',120)}" /><span class="field__error"></span></div>
        <div class="field"><span class="field__label">启用状态</span>
          <label class="switch"><input id="fEnabled" type="checkbox" ${!p || p.enabled ? 'checked' : ''} /><span class="switch__track"></span><span>启用后模型对外可见</span></label></div>
      </div>
      <div class="error-banner" id="formError" hidden><span>!</span><span></span></div>`;
  }
  function readForm() {
    return {
      name: $('#fName').value.trim(), display_name: $('#fDisplay').value.trim(),
      base_url: $('#fBase').value.trim(), api_key: $('#fKey').value,
      color: colorPicker.hex,
      api_keys: $('#fKey').value.split(/[,\n\r]+/).map(x => x.trim()).filter(Boolean),
      limit: readLimitEditor($('#providerLimit .limit-editor')).rule,
      model_limits: Object.fromEntries(modelPicker.items.filter(x => x.limit).map(x => [x.id, x.limit])),
      models: modelPicker.fetched ? modelPicker.items.filter(x => x.checked).map(x => x.id) : modelPicker.initial,
      timeout_secs: Number($('#fTimeout').value) || 120, enabled: $('#fEnabled').checked,
    };
  }
  function validateForm(showAll) {
    const f = readForm(); let ok = true;
    const set = (key, msg) => {
      const el = $(`.field[data-field="${key}"]`); if (!el) return;
      const err = $('.field__error', el);
      if (msg) { el.classList.add('has-error'); el.classList.remove('is-valid'); if (err) err.textContent = msg; ok = false; }
      else { el.classList.remove('has-error'); el.classList.add('is-valid'); }
    };
    if (showAll || f.name) set('name', !f.name ? '必填：前缀名不能为空' : /[\/@\s]/.test(f.name) ? '不能包含 / @ 或空白字符' : '');
    if (showAll || f.base_url) set('base_url', /^https?:\/\//.test(f.base_url) ? '' : '需以 http:// 或 https:// 开头');
    if (showAll || f.timeout_secs) set('timeout_secs', f.timeout_secs >= 1 && f.timeout_secs <= 3600 ? '' : '范围 1~3600 秒');
    if (showAll) {
      let limitOk = readLimitEditor($('#providerLimit .limit-editor')).ok;
      $$('#modelList .model-opt__editor .limit-editor').forEach(ed => { if (!readLimitEditor(ed).ok) limitOk = false; });
      set('limit', limitOk ? '' : '窗口 1~86400 秒、上限 1~1000000');
    }
    return ok;
  }
  function openProviderForm(p = null, prefill = null) {
    dirty = false;
    modelPicker = { items: (p ? (p.models || []).slice() : []).map(id => ({ id, checked:true, limit: (p.model_limits || {})[id] || null })), initial: (p ? (p.models || []).slice() : []), fetched:false, limitOpen:'' };
    openModal({
      title: p ? '编辑提供商' : '添加提供商',
      subtitle: p ? `ID: ${p.id} · 修改后即时写回 config.toml` : '接入一个 OpenAI 兼容的 AI 服务',
      width: 720,
      content: providerFormHTML(p, prefill),
      buttons: [
        { label:'取消', variant:'btn--ghost', loading:false, onClick:() => closeModal(true) },
        { label: p ? '保存修改' : '确认添加', variant:'btn--primary', onClick: async (btn) => {
            if (!validateForm(true)) { const b = $('#formError'); b.hidden = false; $('span:last-child', b).textContent = '请先修正标红的字段'; toast('表单校验未通过', 'error'); btn.classList.remove('is-loading'); return; }
            const input = readForm();
            if (p) {
              const res = await put(`/api/providers/${encodeURIComponent(p.id)}`, input);
              if (res === null) { const i = S.providers.findIndex(x => x.id === p.id);
                const merged = { ...S.providers[i], ...input, api_keys: input.api_keys.length ? input.api_keys : (S.providers[i].api_keys || []) };
                merged.aliases = merged.models.map(m => `@${merged.name}/${m}`); merged.model_count = merged.models.length;
                S.providers[i] = merged; offlineHint(); }
            } else {
              const res = await post('/api/providers', input);
              if (res === null) { const np = { ...input, id:'local'+Date.now(), protocol:'openai', key_hints:input.api_keys.map(k=>'••••'+k.slice(-4)), aliases:input.models.map(m=>`@${input.name}/${m}`), model_count:input.models.length }; S.providers.push(np); offlineHint(); }
            }
            dirty = false;
            toast(p ? '提供商已更新' : '提供商已添加');
            closeModal(true); await loadAll();
        } },
      ],
      // 异步关闭确认提示：有未保存改动时，关闭前做一次异步检查
      onClose: () => dirty ? new Promise(res => setTimeout(() => { toast('已放弃未保存的修改', 'warn'); res(); }, 900)) : null,
    });
    initColorPicker(p);
    $('#providerLimit').innerHTML = limitEditorHTML(p ? p.id : '', p ? p.limit : null, 'provider');
    bindLimitEditor('#providerLimit .limit-editor');
    renderModels();
    $('#fetchModelsBtn').onclick = (e) => doFetchModels(p, e.currentTarget);
    $('#modelFilter').oninput = () => renderModels();
    $('#modelSelectAll').onclick = () => { modelPicker.items.forEach(x => x.checked = true); dirty = true; renderModels(); };
    $('#modelInvert').onclick = () => { modelPicker.items.forEach(x => x.checked = !x.checked); dirty = true; renderModels(); };
    $('#modelClear').onclick = () => { modelPicker.items.forEach(x => x.checked = false); dirty = true; renderModels(); };
    $$('#modalBody input:not(#modelFilter):not(#colorHue):not(#colorSat):not(#colorVal), #modalBody textarea').forEach(el => {
      el.addEventListener('input', () => { dirty = true; validateForm(false); $('#formError').hidden = true; });
      el.addEventListener('blur', () => validateForm(false));
    });
  }

  /* ---------------- 表格：搜索 / 筛选 / 排序 / 分页 / 全选 / 批量 / 拖拽 ---------------- */
  function filtered() {
    const kw = S.keyword.trim().toLowerCase();
    let rows = S.providers.filter(p => {
      const hit = !kw || [p.name, p.display_name, p.base_url, ...(p.models||[]), ...(p.aliases||[])].join(' ').toLowerCase().includes(kw);
      const st = S.status === 'all' || (S.status === 'enabled' ? p.enabled : !p.enabled);
      return hit && st;
    });
    const key = S.sortKey || (S.sort === 'name' ? 'label' : S.sort === 'models' ? 'model_count' : S.sort === 'enabled' ? 'enabled' : '');
    if (key) rows = rows.slice().sort((a,b) => {
      const va = key === 'label' ? (a.display_name || a.name) : a[key];
      const vb = key === 'label' ? (b.display_name || b.name) : b[key];
      if (typeof va === 'boolean') return (Number(vb) - Number(va)) * S.sortDir;
      if (typeof va === 'number') return (vb - va) * S.sortDir;
      return String(va).localeCompare(String(vb)) * S.sortDir;
    });
    return rows;
  }
  function providerRow(p) {
    const c = p.color || palette[0];
    const aliases = (p.aliases || p.models.map(m=>`@${p.name}/${m}`));
    return `<tr draggable="true" data-id="${esc(p.id)}" class="${S.selected.has(p.id) ? 'is-selected' : ''}">
      <td class="col-check" data-label="选择"><input type="checkbox" class="row-check" ${S.selected.has(p.id) ? 'checked' : ''} aria-label="选择 ${esc(p.name)}" /></td>
      <td class="col-drag" data-label=""><span class="drag-handle" title="拖拽排序">⋮⋮</span></td>
      <td data-label="提供商"><div class="provider-cell"><div class="provider-cell__logo" style="background:${esc(c)}">${esc((p.display_name||p.name).slice(0,1).toUpperCase())}</div>
        <div><strong>${esc(p.display_name || p.name)}</strong><small>@${esc(p.name)} · ${esc(p.protocol||'openai')}</small></div></div></td>
      <td data-label="Base URL"><div class="url-cell" title="${esc(p.base_url)}">${esc(p.base_url)}</div></td>
      <td data-label="模型">${p.model_count != null ? p.model_count : (p.models||[]).length}</td>
      <td data-label="模型别名"><div class="alias-cell">${aliases.slice(0,3).map(a=>`<span class="alias-tag">${esc(a)}</span>`).join('')}${aliases.length>3?`<span class="alias-tag alias-tag--more">+${aliases.length-3}</span>`:''}</div></td>
      <td data-label="状态"><span class="status-badge ${p.enabled ? 'is-on' : 'is-off'}">${p.enabled ? '已启用' : '已停用'}</span></td>
      <td class="col-actions" data-label="操作"><div class="row-actions">
        <button class="btn btn--ghost btn--xs" data-row="edit" title="编辑">编辑</button>
        <button class="btn btn--ghost btn--xs" data-row="refresh" title="从上游 /models 刷新并覆盖模型列表">刷新模型</button>
        <button class="btn btn--ghost btn--xs" data-row="toggle" title="启用/停用">${p.enabled ? '停用' : '启用'}</button>
        <button class="btn btn--ghost btn--xs" data-row="delete" title="删除" style="color:var(--color-danger)">删除</button>
      </div></td></tr>`;
  }
  function renderTable() {
    const rows = filtered();
    const pages = Math.max(1, Math.ceil(rows.length / S.pageSize));
    S.page = Math.min(S.page, pages);
    const slice = rows.slice((S.page-1)*S.pageSize, S.page*S.pageSize);
    $('#providerBody').innerHTML = slice.map(providerRow).join('');
    $('#tableEmpty').hidden = rows.length > 0;
    $('#pagerInfo').textContent = `共 ${rows.length} 条 · 第 ${S.page}/${pages} 页`;
    $('#pagerPages').innerHTML = `<button class="page-btn" data-page="prev" ${S.page===1?'disabled':''}>‹</button>` +
      Array.from({length:pages}, (_,i) => `<button class="page-btn ${S.page===i+1?'is-active':''}" data-page="${i+1}">${i+1}</button>`).join('') +
      `<button class="page-btn" data-page="next" ${S.page===pages?'disabled':''}>›</button>`;
    const all = $('#selectAll');
    const pageIds = slice.map(r => r.id);
    all.checked = pageIds.length > 0 && pageIds.every(id => S.selected.has(id));
    all.indeterminate = !all.checked && pageIds.some(id => S.selected.has(id));
    $('#bulkBtn').disabled = S.selected.size === 0;
    $('#selectionBar').hidden = S.selected.size === 0;
    $('#selectionCount').textContent = S.selected.size;
    $$('th[data-sort]').forEach(th => th.classList.toggle('is-sorted', th.dataset.sort === (S.sortKey || '')));
    bindRows();
  }
  function bindRows() {
    $$('#providerBody tr').forEach(tr => {
      const id = tr.dataset.id;
      $('.row-check', tr).onchange = (e) => { e.target.checked ? S.selected.add(id) : S.selected.delete(id); renderTable(); };
      $$('[data-row]', tr).forEach(btn => btn.onclick = async () => {
        const p = S.providers.find(x => x.id === id); if (!p) return;
        const action = btn.dataset.row;
        if (action === 'edit') return openProviderForm(p);
        if (action === 'refresh') {
          btn.classList.add('is-loading'); btn.disabled = true;
          let d;
          try { d = await api(`/api/providers/${encodeURIComponent(id)}/models`); }
          catch (e) { toast(`刷新失败：${e.message || '上游不可用'}`, 'error'); }
          btn.classList.remove('is-loading'); btn.disabled = false;
          if (!d) { toast('服务未连接：无法刷新模型', 'warn'); return; }
          const ids = d.data || [], before = (p.models || []).length;
          // 以上游列表为准，直接覆盖已加入模型
          const input = { name:p.name, display_name:p.display_name, base_url:p.base_url, api_key:'',
            color:p.color || '#7c6cff', models:ids, timeout_secs:p.timeout_secs || 120, enabled:p.enabled };
          try {
            const res = await put(`/api/providers/${encodeURIComponent(id)}`, input);
            if (res === null) { p.models = ids; p.aliases = ids.map(m => `@${p.name}/${m}`); p.model_count = ids.length; renderTable(); buildTopology(); offlineHint(); return; }
          } catch (e) { toast(`写入失败：${e.message}`, 'error'); return; }
          toast(`已刷新模型：上游 ${ids.length} 个（原 ${before} 个）`, 'success');
          await loadAll(); return;
        }
        if (action === 'toggle') {
          const res = await post(`/api/providers/${encodeURIComponent(id)}/toggle`);
          if (res === null) { p.enabled = !p.enabled; offlineHint(); }
          toast(p.enabled ? '已启用' : '已停用'); await loadAll(); return;
        }
        if (action === 'delete') confirmDelete([id]);
      });
      // 拖拽排序
      tr.addEventListener('dragstart', (e) => { tr.classList.add('is-dragging'); e.dataTransfer.setData('text/plain', id); e.dataTransfer.effectAllowed = 'move'; });
      tr.addEventListener('dragend', () => { tr.classList.remove('is-dragging'); $$('.drag-over').forEach(x=>x.classList.remove('drag-over')); });
      tr.addEventListener('dragover', (e) => { e.preventDefault(); tr.classList.add('drag-over'); });
      tr.addEventListener('dragleave', () => tr.classList.remove('drag-over'));
      tr.addEventListener('drop', async (e) => {
        e.preventDefault(); tr.classList.remove('drag-over');
        const from = e.dataTransfer.getData('text/plain'); if (!from || from === id) return;
        const arr = S.providers.slice(); const a = arr.findIndex(x=>x.id===from), b = arr.findIndex(x=>x.id===id);
        const [m] = arr.splice(a,1); arr.splice(b,0,m); S.providers = arr;
        const res = await post('/api/providers/reorder', { ids: arr.map(x=>x.id) });
        if (res === null) offlineHint(); else toast('排序已保存');
        renderTable(); buildTopology();
      });
    });
  }
  function confirmDelete(ids) {
    openModal({ title:'删除确认', subtitle:'该操作不可撤销', width:420,
      content:`<p class="confirm-text">确定删除选中的 <strong>${ids.length}</strong> 个提供商吗？其下所有模型别名将同时失效。</p>`,
      buttons:[
        { label:'取消', variant:'btn--ghost', loading:false, onClick:()=>closeModal(true) },
        { label:'确认删除', variant:'btn--danger', onClick: async () => {
            const res = await post('/api/providers/bulk', { ids, action:'delete' });
            if (res === null) { S.providers = S.providers.filter(p=>!ids.includes(p.id)); offlineHint(); }
            ids.forEach(i=>S.selected.delete(i));
            toast(`已删除 ${ids.length} 个提供商`); closeModal(true); await loadAll();
        } },
      ] });
  }
  $('#selectAll').onchange = (e) => {
    const rows = filtered().slice((S.page-1)*S.pageSize, S.page*S.pageSize);
    rows.forEach(r => e.target.checked ? S.selected.add(r.id) : S.selected.delete(r.id));
    renderTable();
  };
  $('#clearSelection').onclick = () => { S.selected.clear(); renderTable(); };
  $('#tableSearch').oninput = (e) => { S.keyword = e.target.value; S.page = 1; renderTable(); };
  $('#globalSearchInput').oninput = (e) => {
    S.keyword = e.target.value; $('#tableSearch').value = e.target.value; S.page = 1; renderTable();
    if (e.target.value && S.tab !== 'providers') switchTab('providers');
  };
  $('#filterStatus').onchange = (e) => { S.status = e.target.value; S.page = 1; renderTable(); };
  $('#filterSort').onchange = (e) => { S.sort = e.target.value; S.sortKey = ''; S.page = 1; renderTable(); };
  $('#pageSize').onchange = (e) => { S.pageSize = +e.target.value; S.page = 1; renderTable(); };
  $$('th[data-sort]').forEach(th => th.onclick = () => {
    const k = th.dataset.sort;
    if (S.sortKey === k) S.sortDir *= -1; else { S.sortKey = k; S.sortDir = 1; }
    renderTable();
  });
  $('#pagerPages').onclick = (e) => {
    const b = e.target.closest('[data-page]'); if (!b) return;
    const v = b.dataset.page;
    S.page = v === 'prev' ? S.page-1 : v === 'next' ? S.page+1 : +v;
    renderTable();
  };
  $('#emptyReset').onclick = () => { S.keyword=''; S.status='all'; S.sort='default'; S.sortKey=''; $('#tableSearch').value=''; $('#globalSearchInput').value=''; $('#filterStatus').value='all'; $('#filterSort').value='default'; renderTable(); };
  $('#bulkBtn').onclick = () => $('#bulkDropdown').classList.toggle('is-open');
  $('#bulkMenu').onclick = async (e) => {
    const b = e.target.closest('[data-bulk]'); if (!b) return;
    $('#bulkDropdown').classList.remove('is-open');
    const ids = [...S.selected]; if (!ids.length) return;
    if (b.dataset.bulk === 'delete') return confirmDelete(ids);
    const action = b.dataset.bulk;
    const res = await post('/api/providers/bulk', { ids, action });
    if (res === null) { S.providers.forEach(p => { if (ids.includes(p.id)) p.enabled = action === 'enable'; }); offlineHint(); }
    toast(action === 'enable' ? `已启用 ${ids.length} 项` : `已停用 ${ids.length} 项`);
    S.selected.clear(); await loadAll();
  };
  document.addEventListener('click', (e) => { if (!e.target.closest('#bulkDropdown')) $('#bulkDropdown').classList.remove('is-open'); });
  $('#logoutBtn').onclick = async () => {
    const btn = $('#logoutBtn');
    btn.classList.add('is-loading'); btn.disabled = true;
    btn.innerHTML = '<span class="spinner"></span><span>退出中…</span>';
    await post('/api/logout').catch(() => {});
    location.href = '/login';
  };

  /* ---------------- 数据加载 ---------------- */
  async function loadLive() {
    const [stats, activity] = await Promise.all([api('/api/stats'), api('/api/activity')]);
    if (stats) { S.stats = stats; S.online = true; }
    if (activity && activity.data) S.activity = activity.data;
    if (!stats) { S.online = false; }
    renderCharts(); renderActivity();
    $('#serviceStatus').textContent = S.online ? '服务运行中 · 已连接' : '服务未连接';
  }
  async function loadAll() {
    const status = await api('/api/auth/status').catch(() => null);
    if (status && status.setup_required) { location.replace('/setup'); return; }
    $('#logoutWrap').hidden = !(status && status.auth_enabled);
    const res = await api('/api/providers');
    if (res && res.data) { S.providers = res.data; S.online = true; }
    else S.online = false;
    await loadLive();
    renderTable(); buildTopology();
  }

  /* ---------------- 启动 ---------------- */
  initTheme();
  switchTab('overview');
  loadAll().catch(() => {});
  setInterval(() => { if (document.visibilityState === 'visible') loadLive().catch(() => {}); }, 12000);
  // 真实模式 300ms 同步活动请求；演示模式每秒随机 1~3 个球
  setInterval(() => { if (document.visibilityState === 'visible' && S.topo.mode === 'real') pollActive(); }, 300);
  setInterval(() => { if (document.visibilityState === 'visible') demoSpawn(); }, 1000);
})();
