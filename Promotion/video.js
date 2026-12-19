/* =========================================================================
   terminal-code · 180s 宣传视频渲染引擎
   纯确定性：所有状态 = f(t)，t 为全局秒数（从 ?t= 或 rAF 推进）
   ========================================================================= */
'use strict';

const W = 1920, H = 1080;
const stage = document.getElementById('stage');

// ---- 时间基准：?t=12.5 或 rAF ----
let play = true;
const qs = new URLSearchParams(location.search);
let jumpT = qs.has('t') ? parseFloat(qs.get('t')) : null;

let start = performance.now();
let t = jumpT != null ? jumpT : 0;
let loopT = jumpT != null ? jumpT : 0;

function frame(now) {
  // 跳帧模式（?t=）：t 固定为该值，画面静止，适合逐帧截图
  if (jumpT != null) {
    t = jumpT;
    loopT = jumpT;
  } else {
    t = (now - start) / 1000;
    loopT = t;
  }
  render(t);
  document.getElementById('progress').style.width = Math.min(100, loopT / 180 * 100) + '%';
  document.getElementById('tag').textContent =
    't=' + loopT.toFixed(2) + 's · ' + Math.round(loopT * 60) + '/1800f' + (jumpT != null ? ' · paused' : '');
  requestAnimationFrame(frame);
}

// ---- 工具函数 ----
function clamp(x, a, b) { return Math.max(a, Math.min(b, x)); }
// 进度 0..1，带 ease
function prog(t0, t1, tt) { return clamp((tt - t0) / (t1 - t0), 0, 1); }
function easeInOut(p) { return p < .5 ? 2 * p * p : 1 - Math.pow(-2 * p + 2, 2) / 2; }
// 区间内是否可见
function inwin(tt, t0, t1) { return tt >= t0 && tt <= t1; }
// 透明度：淡入 t0..t1，淡出 t2..t3
function alpha(tt, t0, t1, t2, t3) {
  if (tt < t0) return 0;
  if (tt <= t1) return easeInOut(prog(t0, t1, tt));
  if (tt < t2) return 1;
  if (tt <= t3) return 1 - easeInOut(prog(t2, t3, tt));
  return 0;
}
// 生成第 n 个字符的 HTML（用于逐字打字）
function typeChars(text, progN, cls) {
  let n = Math.floor(progN);
  let out = '';
  for (let i = 0; i < text.length && i < n; i++) {
    out += '<span class="' + cls + '" style="opacity:1">' + esc(text[i]) + '</span>';
  }
  return out;
}
function esc(s) {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}
// 单元素辅助：定位
function pos(el, x, y, w, h) {
  el.style.left = x + 'px'; el.style.top = y + 'px';
  if (w != null) el.style.width = w + 'px';
  if (h != null) el.style.height = h + 'px';
}
// 设置可见/透明度（把 element 指针存起来，渲染时设置 style）
function setAlpha(el, a) { el.style.opacity = a; el.style.visibility = a > 0.001 ? 'visible' : 'hidden'; }

// =========================================================================
// 全局舞台容器
// =========================================================================

// ---- 镜头 1：0-12s 空白终端进入 + 标题逐字打出 ----
// ---- 镜头 2：12-40s 完整布局展开 + 高亮 ----
// ---- 镜头 3：40-85s 能力快切 ----
// ---- 镜头 4：85-120s PTY cargo test ----
// ---- 镜头 5：120-145s pdb 调试 ----
// ---- 镜头 6：145-165s 快捷键轮播 ----
// ---- 镜头 7：165-180s 收束 + 定格 ----

// 构建静态骨架（每帧重算 style，但 DOM 一次性创建）
function build() {
  stage.innerHTML = '';

  // ===== 镜头 1：标题 =====
  const shot1 = document.createElement('div');
  shot1.className = 'bigtype';
  shot1.id = 'shot1';
  shot1.style.top = '360px';
  shot1.style.left = '0'; shot1.style.width = '1920px';
  shot1.innerHTML =
    '<div class="cmd"><span class="prompt">❯_</span><span id="t1-title"></span><span id="t1-cur" class="cursor"></span></div>' +
    '<div class="sub" id="t1-sub">一个从零实现的终端 IDE · <span style="color:#5c6370">built with Rust</span></div>';
  stage.appendChild(shot1);

  // ===== 镜头 2：终端布局骨架 =====
  const skel = document.createElement('div');
  skel.id = 'skel';
  skel.style.cssText = 'position:absolute;top:0;left:0;width:1920px;height:1080px;background:var(--bg-3);';
  skel.style.background = '#21252b';
  skel.innerHTML = `
    <div id="m-bar" class="panel" style="left:0;top:0;width:1920px;height:40px;border:none;border-bottom:1px solid var(--border);background:#282c34;display:flex;align-items:center;padding:0 16px;gap:26px;">
      <span style="color:var(--fg-bright);font-weight:700;font-family:var(--mono)">❯_ terminal-code</span>
      <span class="tb">File</span><span class="tb">Edit</span><span class="tb">View</span><span class="tb">Run</span><span class="tb">Debug</span><span class="tb">Help</span>
    </div>
    <div id="m-toolbar" class="panel" style="left:0;top:41px;width:1920px;height:38px;border:none;border-bottom:1px solid var(--border);background:#21252b;display:flex;align-items:center;padding:0 12px;gap:6px;">
      <button class="tbtn on">New</button><button class="tbtn">Open</button><button class="tbtn">Save</button>
      <span class="sep"></span><button class="tbtn">Run</button><button class="tbtn">Stop</button><button class="tbtn">Debug</button>
      <span class="sep"></span><button class="tbtn">Term</button><button class="tbtn">Agent</button><button class="tbtn">SysTerm</button>
    </div>
    <div id="m-tabs" class="panel" style="left:0;top:80px;width:1920px;height:36px;border:none;border-bottom:1px solid var(--border);background:#282c34;display:flex;align-items:center;padding:0 12px;gap:2px;">
      <span id="tab-main" class="tb" style="background:var(--panel);border:1px solid var(--border);padding:4px 14px;border-radius:4px 4px 0 0;color:var(--fg-bright)">● main.rs</span>
      <span class="tb">● lib.rs</span>
      <span class="tb" style="margin-left:auto;color:#5c6370">Rust · UTF-8</span>
    </div>

    <div id="m-tree" class="panel" style="left:0;top:117px;width:300px;height:770px;border:none;border-right:1px solid var(--border);background:#21252b;padding:10px 6px;font-size:16px;line-height:1.9;overflow:hidden;">
      <div id="tree-body"></div>
    </div>
    <div id="m-edit" class="panel" style="left:301px;top:117px;width:1100px;height:770px;border:none;background:#282c34;padding:0;overflow:hidden;">
      <div id="edit-body" style="display:flex;height:100%;font-family:var(--mono);font-size:18px;line-height:1.85;padding:12px 0;"></div>
    </div>
    <div id="m-agent" class="panel" style="left:1402px;top:117px;width:518px;height:770px;border:none;border-left:1px solid var(--border);background:#21252b;padding:10px;font-size:15px;">
      <div id="agent-body"></div>
    </div>

    <div id="m-dock" class="panel" style="left:0;top:888px;width:1920px;height:152px;border:none;border-top:1px solid var(--border);background:#1b1f24;">
      <div style="display:flex;gap:2px;padding:2px 12px;border-bottom:1px solid var(--border);background:#21252b;font-size:14px;">
        <span id="dock-term" class="tb">Terminal</span>
        <span id="dock-dbg" class="tb">Debug</span>
        <span class="tb" style="margin-left:auto;color:#5c6370">IDLE</span>
      </div>
      <div id="dock-body" style="padding:8px 14px;font-size:16px;font-family:var(--mono);color:var(--fg);overflow:hidden;height:110px;line-height:1.6;"></div>
    </div>

    <div id="m-status" class="panel" style="left:0;top:1041px;width:1920px;height:39px;border:none;border-top:1px solid var(--border);background:#282c34;display:flex;align-items:center;padding:0 16px;gap:22px;font-size:14px;color:var(--fg);">
      <span id="st-mode">INSERT</span><span id="st-path">src/main.rs</span>
      <span style="margin-left:auto" id="st-ln">Ln 12, Col 34</span><span id="st-save">Saved</span><span id="st-theme">One Dark</span>
    </div>
    <div id="m-hints" class="panel" style="left:0;top:1080px;width:1920px;height:0;border:none;"></div>
  `;
  stage.appendChild(skel);

  // 填充文件树
  const tree = [
    ['▾ terminal-code', 'dir'],
    ['  ▸ src', 'dir'],
    ['    main.rs', 'file', 'sel'],
    ['    editor.rs', 'file'],
    ['    agent.rs', 'file'],
    ['    debug.rs', 'file'],
    ['  ▸ docs', 'dir'],
    ['    terminal-code.png', 'file'],
    ['  Cargo.toml', 'file'],
    ['  README.md', 'file'],
  ];
  const tb = document.getElementById('tree-body');
  tree.forEach(r => {
    const d = document.createElement('div');
    d.textContent = r[0];
    d.style.whiteSpace = 'pre';
    if (r[2] === 'sel') { d.style.background = 'var(--blue)'; d.style.color = '#111'; }
    else if (r[1] === 'dir') d.style.color = 'var(--fg-bright)';
    tb.appendChild(d);
  });

  // 填充编辑器代码
  const code = [
    '1', 'use std::env;',
    '2', '',
    '3', 'fn main() {',
    '4', '    let args: Vec<String> = env::args().collect();',
    '5', '    let app = TerminalApp::from_config();',
    '6', '    app.run();',
    '7', '}',
    '8', '',
    '9', '// 内嵌真实终端 · 智能体 · 调试',
    '10', '// 不离开终端，写完整个项目',
  ];
  // 拆分 gutter / 代码
  const gutEl = document.createElement('div');
  gutEl.className = 'gut'; gutEl.style.padding = '0 14px'; gutEl.style.flex = '0 0 auto';
  const codeEl = document.createElement('div');
  codeEl.style.padding = '0 12px'; codeEl.style.flex = '1 1 auto';
  const gv = ['1','2','3','4','5','6','7','8','9','10'];
  gv.forEach(n => { const d = document.createElement('div'); d.textContent = n; gutEl.appendChild(d); });
  const cv = [
    '<span class="kw">use</span> <span class="ty">std</span>::<span class="ty">env</span>;',
    '',
    '<span class="kw">fn</span> <span class="fn">main</span>() {',
    '&nbsp;&nbsp;&nbsp;&nbsp;<span class="kw">let</span> <span class="va">args</span>: <span class="ty">Vec</span>&lt;<span class="ty">String</span>&gt; = <span class="ty">env</span>::<span class="fn">args</span>().<span class="fn">collect</span>();',
    '&nbsp;&nbsp;&nbsp;&nbsp;<span class="kw">let</span> <span class="va">app</span> = <span class="ty">TerminalApp</span>::<span class="fn">from_config</span>();',
    '&nbsp;&nbsp;&nbsp;&nbsp;<span class="va">app</span>.<span class="fn">run</span>();',
    '}',
    '',
    '<span class="cm">// 内嵌真实终端 · 智能体 · 调试</span>',
    '<span class="cm">// 不离开终端，写完整个项目</span>',
  ];
  cv.forEach(h => { const d = document.createElement('div'); d.innerHTML = h; codeEl.appendChild(d); });
  document.getElementById('edit-body').appendChild(gutEl);
  document.getElementById('edit-body').appendChild(codeEl);

  // 填充 Agent 侧栏
  const agent = document.getElementById('agent-body');
  agent.innerHTML = `
    <div style="display:flex;align-items:center;gap:8px;border-bottom:1px solid var(--border);padding-bottom:8px;margin-bottom:10px;">
      <span style="color:var(--green);font-weight:700">❯_</span><b style="color:var(--fg-bright)">Agent</b>
      <span style="margin-left:auto;color:#5c6370;font-size:13px">qwen3:4b</span>
    </div>
    <div id="agent-chat" style="display:flex;flex-direction:column;gap:8px;font-size:14px;"></div>
    <div style="display:flex;gap:6px;border-top:1px solid var(--border);padding-top:8px;margin-top:10px;">
      <input id="agent-input" readonly value="解释当前文件" style="flex:1;background:var(--bg-3);border:1px solid var(--border);color:var(--fg);font-family:var(--mono);font-size:14px;padding:6px 8px;border-radius:4px" />
      <button class="tbtn" id="agent-send" style="border:1px solid var(--border)">Send</button>
      <button class="tbtn" id="agent-ins" style="border:1px solid var(--border)">Insert</button>
    </div>
  `;
}

// =========================================================================
// render(t)：核心确定性渲染
// =========================================================================
function render(tt) {
  if (!document.getElementById('shot1')) build();

  // ===== 镜头 1：0-12s =====
  const shot1 = document.getElementById('shot1');
  const title = 'terminal-code';
  const p1 = prog(0, 2.2, tt);          // 标题逐字 0-2.2s
  document.getElementById('t1-title').innerHTML = typeChars(title, p1 * title.length, '');
  const t1c = document.getElementById('t1-cur');
  // 光标：2.2s 后闪烁（用 t 的周期函数，确定性）
  const blink = (Math.sin(tt * 6) > 0);
  t1c.style.opacity = (tt < 2.2) ? (blink ? 1 : 0) : (blink ? 1 : 0);
  const sub = document.getElementById('t1-sub');
  setAlpha(sub, alpha(tt, 2.2, 3.2, 10.5, 11.8));

  // 镜头1整体淡出进入镜头2
  setAlpha(shot1, alpha(tt, 0, 0, 11.5, 12));

  // ===== 镜头 2：12-40s 布局展开 + 高亮 =====
  const skel = document.getElementById('skel');
  // 镜头2 主体：12-40s 可见
  setAlpha(skel, alpha(tt, 11.5, 12.5, 178.5, 179.5));

  // 各面板滑入（t 分窗）
  const bar = document.getElementById('m-bar');
  setAlpha(bar, alpha(tt, 12, 12.6, 179, 180));
  const tbar = document.getElementById('m-toolbar');
  setAlpha(tbar, alpha(tt, 12.4, 13, 179, 180));
  const tabs = document.getElementById('m-tabs');
  setAlpha(tabs, alpha(tt, 12.8, 13.4, 179, 180));

  // 三栏 + dock 依次出现
  const treeP = document.getElementById('m-tree');
  setAlpha(treeP, alpha(tt, 13.4, 14.2, 179, 180));
  const editP = document.getElementById('m-edit');
  setAlpha(editP, alpha(tt, 13.8, 14.6, 179, 180));
  const agentP = document.getElementById('m-agent');
  setAlpha(agentP, alpha(tt, 14.2, 15, 179, 180));
  const dockP = document.getElementById('m-dock');
  setAlpha(dockP, alpha(tt, 14.6, 15.4, 179, 180));
  const statusP = document.getElementById('m-status');
  setAlpha(statusP, alpha(tt, 15.0, 15.8, 179, 180));

  // ===== 镜头 3：40-85s 能力快切 =====
  renderShots3(tt);
  // 镜头2 的元素在 40-85 期间保持舞台背景（隐藏/降透明度由 renderShots3 控制）
  // ===== 镜头 4：85-120s PTY =====
  renderShots4(tt);
  // ===== 镜头 5：120-145s pdb =====
  renderShots5(tt);
  // ===== 镜头 6：145-165s 快捷键 =====
  renderShots6(tt);
  // ===== 镜头 7：165-180s 收束 + 定格 =====
  renderShots7(tt);
}

// 镜头 3 的具体实现：能力画板（40-85s）
let s3elms = null;
function renderShots3(tt) {
  if (!s3elms) {
    s3elms = { boards: {} };
    // 能力画板：语法 / 补全 / 拖拽 / Markdown / 图片
    const caps = [
      { id: 'syn', x: 120,  y: 120, w: 1680, h: 780, title: '<b>语法高亮</b> · One Dark / Paper 双主题' },
      { id: 'comp', x: 120, y: 120, w: 1680, h: 780, title: '<b>项目级补全</b> · Ctrl+Space' },
      { id: 'drag', x: 120, y: 120, w: 1680, h: 780, title: '<b>跨行拖拽</b> · 鼠标选中' },
      { id: 'md', x: 120, y: 120, w: 1680, h: 780, title: '<b>Markdown / 图片</b> · Ctrl+Shift+V 视图切换' },
    ];
    caps.forEach(c => {
      const el = document.createElement('div');
      el.className = 'board';
      el.id = 'cap-' + c.id;
      el.style.left = c.x + 'px'; el.style.top = c.y + 'px';
      el.style.width = c.w + 'px'; el.style.height = c.h + 'px';
      el.style.display = 'flex'; el.style.flexDirection = 'column';
      el.innerHTML = '<div class="b-title">' + c.title + '</div><div class="b-body" style="flex:1;overflow:hidden;position:relative;padding:10px;"></div>';
      stage.appendChild(el);
      s3elms.boards[c.id] = el;
    });

    // 语法高亮代码（放缩到画板）
    s3elms.synBody = document.querySelector('#cap-syn .b-body');
    s3elms.synBody.style.fontSize = '26px';
    s3elms.synBody.style.lineHeight = '2.1';
    s3elms.synBody.style.fontFamily = 'var(--mono)';
    s3elms.synBody.innerHTML =
      '<span class="kw">fn</span> <span class="fn">main</span>() {<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;<span class="kw">let</span> <span class="va">mut</span> <span class="va">x</span> = <span class="ct">42</span>;<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;<span class="kw">if</span> <span class="va">x</span> &gt; <span class="ct">0</span> {<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;<span class="fn">println!</span>(<span class="st">"pos: {}"</span>, <span class="va">x</span>);<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;} <span class="kw">else</span> {<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;<span class="fn">println!</span>(<span class="st">"neg"</span>);<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;}<br/>' +
      '}';

    // 补全弹窗（叠在 comp 画板右下）
    const pop = document.createElement('div');
    pop.className = 'pop';
    pop.id = 'comp-pop';
    pop.style.left = '1060px'; pop.style.top = '360px';
    pop.style.width = '500px';
    pop.innerHTML =
      '<div class="pop__head">完成 · 128 候选 &nbsp;<span style="color:#5c6370">Ctrl+Space</span></div>' +
      '<div class="pop__row sel"><span class="k">from_config</span><span class="meta">fn</span></div>' +
      '<div class="pop__row"><span class="k">from_bytes</span><span class="meta">fn</span></div>' +
      '<div class="pop__row"><span class="k">from_str</span><span class="meta">fn</span></div>' +
      '<div class="pop__row"><span class="k">for_each</span><span class="meta">method</span></div>' +
      '<div class="pop__row"><span class="k">format!</span><span class="meta">macro</span></div>' +
      '<div class="pop__row"><span class="k">from_utf8</span><span class="meta">fn</span></div>';
    stage.appendChild(pop);
    s3elms.pop = pop;

    // 拖拽选区（叠在 drag 画板里）
    s3elms.sel = document.createElement('div');
    s3elms.sel.className = 'sel-block';
    s3elms.sel.style.left = '180px'; s3elms.sel.style.top = '420px';
    s3elms.sel.style.height = '150px';
    s3elms.sel.style.width = '0px';
    stage.appendChild(s3elms.sel);
    // 拖拽画板内的代码底
    s3elms.dragBody = document.querySelector('#cap-drag .b-body');
    s3elms.dragBody.style.fontSize = '26px'; s3elms.dragBody.style.lineHeight = '2.1';
    s3elms.dragBody.style.fontFamily = 'var(--mono)';
    s3elms.dragBody.innerHTML =
      '<span class="kw">let</span> <span class="va">lines</span> = <span class="va">text</span>.<span class="fn">lines</span>();<br/>' +
      '<span class="kw">for</span> <span class="va">line</span> <span class="kw">in</span> <span class="va">lines</span> {<br/>' +
      '&nbsp;&nbsp;&nbsp;&nbsp;<span class="fn">println!</span>(<span class="st">"{}"</span>, <span class="va">line</span>);<br/>' +
      '}';

    // Markdown 预览
    s3elms.mdBody = document.querySelector('#cap-md .b-body');
    s3elms.mdBody.innerHTML =
      '<div style="color:var(--fg-bright);font-size:44px;font-weight:700;margin-bottom:14px;font-family:var(--sans)"># terminal-code</div>' +
      '<div style="color:var(--fg);font-size:26px;margin-bottom:14px;font-family:var(--sans)">一个 <strong>终端 IDE</strong>，从零实现。</div>' +
      '<pre style="background:var(--bg-3);padding:14px;border:1px solid var(--border);font-size:20px;font-family:var(--mono)">' +
      '<span class="kw">use</span> <span class="ty">ratatui</span>;<br/><span class="kw">fn</span> <span class="fn">main</span>() { … }</pre>' +
      '<div style="margin-top:14px;color:var(--green);font-size:22px;font-family:var(--sans)">▶ 图片预览 · Unicode 半块渲染</div>';

    // 图片半块渲染（色块渐变）叠在 md 画板下方/右侧
    s3elms.pix = document.createElement('div');
    s3elms.pix.className = 'pixgrid';
    s3elms.pix.style.left = '1300px'; s3elms.pix.style.top = '360px';
    s3elms.pix.style.position = 'absolute';
    s3elms.pix.style.fontSize = '10px'; s3elms.pix.style.lineHeight = '1';
    s3elms.pix.style.letterSpacing = '0';
    s3elms.pix.style.whiteSpace = 'pre';
    s3elms.pix.style.zIndex = '31';
    let rows = [];
    for (let r = 0; r < 30; r++) {
      let line = '';
      for (let c = 0; c < 64; c++) {
        const shade = Math.min(1, (r + c) / 58);
        line += shade > 0.8 ? '█' : shade > 0.5 ? '▀' : shade > 0.2 ? '▄' : ' ';
      }
      rows.push(line);
    }
    s3elms.pix.textContent = rows.join('\n');
    s3elms.pix.style.color = 'var(--blue)';
    stage.appendChild(s3elms.pix);
  }

  const b = s3elms.boards;
  // 4 个时段：语法 40-45，补全 45-52，拖拽 52-60，MD+图片 60-80，收尾 80-85
  setAlpha(b.syn, alpha(tt, 40, 41, 44.5, 45.5));
  setAlpha(b.comp, alpha(tt, 45, 46, 51.5, 52.5));
  setAlpha(b.drag, alpha(tt, 52, 53, 59.5, 60.5));
  setAlpha(b.md, alpha(tt, 60, 61, 79.5, 80.5));

  // 补全弹窗（45-52 期间淡入淡出）
  setAlpha(s3elms.pop, alpha(tt, 45.6, 46.4, 51.2, 51.9));
  // 拖拽选区宽度增长（52-57），57-59 保持，59-60 收起
  const dw = 700 * prog(52.8, 57.5, tt) * (1 - prog(59.3, 60, tt));
  s3elms.sel.style.width = Math.max(0, dw) + 'px';
  setAlpha(s3elms.sel, alpha(tt, 52.8, 53.4, 59.2, 60));

  // 图片半块：70-79.5 可见
  setAlpha(s3elms.pix, alpha(tt, 70, 71, 79.2, 80));
}

// ---- 镜头 4：85-120s 内嵌真实终端（PTY）cargo test ----
let s4init = false;
function renderShots4(tt) {
  const dockBody = document.getElementById('dock-body');
  // 镜头4 窗口：85-119s；此时保持 skel 可见，Dock 放大突出
  if (!s4init) {
    s4init = true;
    // 放大 Dock
    const d = document.getElementById('m-dock');
    d.style.top = '620px'; d.style.height = '420px';
    d.querySelector('div').style.borderBottom = '1px solid var(--border)';
    dockBody.style.height = '360px';
    dockBody.style.fontSize = '20px';
    dockBody.style.lineHeight = '1.7';
    dockBody.style.padding = '14px 18px';
    // Terminal 标签高亮
    document.getElementById('dock-term').style.background = 'var(--blue)';
    document.getElementById('dock-term').style.color = '#111';
    document.getElementById('dock-term').style.padding = '2px 10px';
    document.getElementById('dock-term').style.borderRadius = '4px';
  }

  // Dock 整体可见（镜头4+5 共用，120s 切 pdb）
  setAlpha(document.getElementById('m-dock'), alpha(tt, 84.5, 85.5, 178.5, 179.5));

  // PTY 输出行：85-100 输入命令，100-119 逐行输出
  if (inwin(tt, 85, 119)) {
    // 提示符
    let out = '<span style="color:var(--green)">PS E:\\terminal-code&gt;</span> ';
    // 输入 cargo test：85-88 逐字
    const cmdTxt = 'cargo test';
    out += '<span style="color:var(--fg-bright)">' + cmdTxt.slice(0, Math.floor(prog(85, 88, tt) * cmdTxt.length)) + '</span>';
    if (tt < 88.2) out += '<span class="cursor"></span>';
    out += '<br/>';
    // 输出行（按下 Enter 88s 后开始，逐行滚动）
    const lines = [
      '   Compiling terminal-code v0.1.0 (E:\\terminal-code)',
      '    Finished `dev` profile [unoptimized + debuginfo]',
      '     Running unittests src/main.rs',
      '',
      'running 57 tests',
      'test editor::tests::caret_col ... ok',
      'test editor::tests::undo_redo ... ok',
      'test syntax::tests::highlight ... ok',
      'test completion::tests::fuzzy_match ... ok',
      'test terminal::tests::pty_spawn ... ok',
      'test agent::tests::context_build ... ok',
      'test debug::tests::pdb_breakpoint ... ok',
      '',
      'test result: ok. 57 passed; 0 failed; 1 ignored',
      '',
    ];
    // 每 1.6s 出一行，从 88s 起
    const nShow = Math.max(0, Math.floor((tt - 88) / 1.6));
    for (let i = 0; i < Math.min(nShow, lines.length); i++) {
      let l = lines[i];
      let cls = '';
      if (l.includes('ok.')) cls = ' style="color:var(--green)"';
      if (l.includes('Compiling') || l.includes('Finished') || l.includes('Running')) cls = ' style="color:#5c6370"';
      out += '<div' + cls + '>' + l + '</div>';
    }
    // 最后的光标
    if (tt > 88 + lines.length * 1.6) out += '<span style="color:var(--green)">PS E:\\terminal-code&gt;</span> <span class="cursor"></span>';
    dockBody.innerHTML = out;
  }
}

// ---- 镜头 5：120-145s pdb 调试 ----
let s5init = false;
function renderShots5(tt) {
  const dockBody = document.getElementById('dock-body');
  if (!s5init) {
    s5init = true;
    // 切到 Debug 标签
    document.getElementById('dock-term').style.background = 'transparent';
    document.getElementById('dock-term').style.color = 'var(--fg)';
    document.getElementById('dock-dbg').style.background = 'var(--blue)';
    document.getElementById('dock-dbg').style.color = '#111';
    document.getElementById('dock-dbg').style.padding = '2px 10px';
    document.getElementById('dock-dbg').style.borderRadius = '4px';
    // 状态 IDLE -> PAUSED
    const st = document.getElementById('m-status').lastElementChild;
    // 编辑区高亮一行（模拟 pdb 命中第 5 行 main）
    // 给编辑器第 5 行加黄底
  }

  // 120-145 显示 Debug 面板
  if (inwin(tt, 120, 145)) {
    let out = '<span style="color:var(--purple)">(Pdb)</span> ';
    const cmd = 'b 5';   // 设断点第 5 行
    out += '<span style="color:var(--fg-bright)">' + cmd.slice(0, Math.floor(prog(120, 123, tt) * cmd.length)) + '</span>';
    if (tt < 123.2) out += '<span class="cursor"></span>';
    out += '<br/>';
    // 命中输出
    if (tt > 123) out += '<div style="color:var(--yellow)">&gt; E:\\terminal-code\\src\\main.py(5)&lt;module&gt;()</div>';
    if (tt > 124) out += '<div>    <span class="bp on"></span>    app.run()</div>';
    if (tt > 125) {
      out += '<div style="color:var(--fg)">(Pdb)</div>';
    }
    if (tt > 127) out += '<div style="color:var(--green)">&gt; current line highlighted · Step / Continue / Break</div>';
    dockBody.innerHTML = out;

    // 编辑区高亮第 5 行（黄色背景块）
    const codeRow = document.getElementById('m-edit');
    if (tt > 124) {
      codeRow.style.outline = '3px solid var(--yellow)';
      codeRow.style.outlineOffset = '-3px';
    } else {
      codeRow.style.outline = 'none';
    }
    // Dock 底部状态：IDLE -> PAUSED
    const dockStatus = document.querySelector('#m-dock .tb[style*="margin-left"]');
    if (dockStatus) dockStatus.textContent = tt > 121 ? 'PAUSED' : 'IDLE';
  }
}
// ---- 镜头 6：145-165s 快捷键轮播 ----
let s6elms = null;
function renderShots6(tt) {
  if (!s6elms) {
    s6elms = {};
    const wrap = document.createElement('div');
    wrap.id = 'shot6';
    wrap.style.position = 'absolute';
    wrap.style.left = '0'; wrap.style.top = '330px';
    wrap.style.width = '1920px';
    wrap.style.textAlign = 'center';
    wrap.style.zIndex = '70';
    wrap.innerHTML =
      '<div style="font-size:22px;color:#5c6370;letter-spacing:2px;margin-bottom:36px">SHORTCUTS</div>' +
      '<div id="s6-kbd" style="font-family:var(--mono);height:130px"></div>' +
      '<div id="s6-desc" style="font-size:34px;color:var(--fg-bright);font-family:var(--sans);margin-top:26px;font-weight:600"></div>';
    stage.appendChild(wrap);
    s6elms.kbd = document.getElementById('s6-kbd');
    s6elms.desc = document.getElementById('s6-desc');
  }

  const s6 = [
    { kbd: ['Ctrl','P'], desc: '命令面板 · 搜索任意操作' },
    { kbd: ['Ctrl','Shift','V'], desc: '视图切换 · 文本 / Markdown / 图片' },
    { kbd: ['F5','F6'], desc: '运行 / 调试 · 一键执行' },
    { kbd: ['Ctrl','`'], desc: '内嵌终端 · PTY 实时' },
    { kbd: ['Ctrl','Alt','T'], desc: '系统终端 · Windows Terminal' },
  ];
  // 每 4s 一条：145-165，共 5 条
  const idx = clamp(Math.floor((tt - 145) / 4), 0, s6.length - 1);
  const item = s6[idx];
  // 单条内淡入淡出
  const local = (tt - 145) % 4;
  const a = alpha(tt, 145 + idx * 4, 145 + idx * 4 + 0.6, 145 + idx * 4 + 3.3, 145 + idx * 4 + 3.9);

  let kh = '';
  item.kbd.forEach(k => { kh += '<span class="kbd">' + k + '</span>'; });
  s6elms.kbd.innerHTML = kh;
  s6elms.desc.textContent = item.desc;
  // 整个 wrap 控制透明度（含收尾淡出 165s）
  const wrapEl = document.getElementById('shot6');
  const aAll = alpha(tt, 144.5, 145.3, 164.5, 165.3);
  setAlpha(wrapEl, aAll * a);
}

// ---- 镜头 7：165-180s 收束 + 定格 ----
let s7init = false;
function renderShots7(tt) {
  if (!s7init) {
    s7init = true;
    // 镜头 7 的中央命令行（叠在最上层）
    const big = document.createElement('div');
    big.className = 'bigtype';
    big.id = 'shot7';
    big.style.top = '360px';
    big.style.left = '0'; big.style.width = '1920px';
    big.innerHTML =
      '<div class="cmd"><span class="prompt">$</span><span id="s7-cmd"></span><span id="s7-cur" class="cursor"></span></div>' +
      '<div class="sub" id="s7-sub"></div>' +
      '<div id="s7-final" style="margin-top:70px;text-align:center"></div>';
    stage.appendChild(big);
  }

  const shot7 = document.getElementById('shot7');
  // 165-168 收束：三栏淡出（skel 会随 render 淡出）
  setAlpha(shot7, alpha(tt, 164.5, 165.5, 180, 180));

  // 打字 cargo run -- src\main.rs
  const cmd = 'cargo run -- src\\main.rs';
  const p = prog(166, 170.5, tt);
  document.getElementById('s7-cmd').innerHTML = typeChars(cmd, p * cmd.length, '');
  const cur = document.getElementById('s7-cur');
  cur.style.opacity = (Math.sin(tt * 6) > 0) ? 1 : 0;

  // 副标题
  const sub = document.getElementById('s7-sub');
  setAlpha(sub, alpha(tt, 171, 172, 179.5, 180));

  // 定格：项目名 + GitHub 链接
  const fin = document.getElementById('s7-final');
  const fa = alpha(tt, 173, 174.5, 179.5, 180);
  setAlpha(fin, fa);
  if (fa > 0) {
    fin.innerHTML =
      '<div style="font-size:60px;font-weight:800;color:var(--fg-bright);font-family:var(--mono)">❯_ <span style="color:var(--blue)">terminal-code</span></div>' +
      '<div style="font-size:26px;color:var(--fg);margin-top:20px;font-family:var(--sans)">一个从零实现的终端 IDE</div>' +
      '<div style="margin-top:30px"><span class="kbd" style="font-size:20px;background:transparent">github.com/transformer1155/TerminalCode</span></div>';
  }
}


build();
requestAnimationFrame(frame);
