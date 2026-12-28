'use strict';
const $ = (s) => document.querySelector(s),
  $$ = (s) => [...document.querySelectorAll(s)];
const esc = (v) =>
  String(v ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
const icon = (s, cl = '') =>
  (icons[s] || icons.world)
    .replace('<svg ', `<svg aria-hidden="true" `)
    .replace('class="icon ', `class="icon ${cl} `);
const button = (go, text, i, cls = '', tip = '', attr = '') =>
  `<button type="button" data-go="${esc(go)}" class="${cls}" ${tip ? 'title="' + esc(tip) + '" aria-label="' + esc(tip) + '"' : ''} ${attr}>${i ? icon(i) : ''}${text}</button>`;
const ib = (go, i, tip, mini = false) => button(go, '', i, mini ? 'ic mini' : 'ic', tip);
const nav = {
  home: ['共享概览', 'layout-dashboard'],
  devices: ['接入设备', 'devices'],
  checks: ['检测记录', 'activity'],
};
const protocols = { direct: '电脑网络', socks5: 'SOCKS5', http: 'HTTP', https: 'HTTPS', auto: '自动识别' };
const endpoint = (p) => (p.kind === 'direct' ? '系统路由 · VPN / TUN' : p.host + ':' + p.port);
const pIcon = (p) =>
  p.id === 'direct'
    ? 'device-desktop'
    : p.id === 'auto'
      ? 'scan'
      : p.kind === 'socks5'
        ? 'server'
        : p.kind === 'https'
          ? 'cloud-lock'
          : 'world';
const pad = (n) => String(n).padStart(2, '0');
const elapsed = (n) => [Math.floor(n / 3600), Math.floor(n / 60) % 60, n % 60].map(pad).join(':');
const size = (n) => {
  n = Number(n) || 0;
  const k = n > 0 ? Math.max(0, Math.min(Math.floor(Math.log(n) / Math.log(1024)), 4)) : 0;
  return [(n / 1024 ** k).toFixed(k > 0 && n / 1024 ** k < 100 ? 1 : 0), ['B', 'KB', 'MB', 'GB', 'TB'][k]];
};
const amount = (n) => size(n).join(' ');
const ms = (n) => (n == null ? '未通过' : n + ' ms');
const blank = ' <span class="fill"></span> ';
async function api(op, data = null) {
  try {
    return await window.__TAURI__.core.invoke('link_command', { op, data });
  } catch (e) {
    throw new Error(String(e));
  }
}
let state,
  st,
  live,
  profile,
  net,
  gateway,
  padded = false,
  device = 0,
  page = 'home',
  site;
let switching = '',
  checking = false,
  polling = false,
  historyList = [],
  lastCheck = null,
  chart = null,
  prev = null,
  serial = 0;
let times = [],
  rx = [],
  tx = [],
  rates = [0, 0];
let toastTimer,
  focusReturn,
  popReturn,
  actions = [],
  focusIndex = 0;
function toast(text, err = false) {
  const el = $('#toast');
  clearTimeout(toastTimer);
  el.className = err ? 'err' : '';
  el.innerHTML = icon(err ? 'alert-circle' : 'check') + esc(text);
  toastTimer = setTimeout(() => el.replaceChildren(), err ? 4800 : 2200);
}
function resetSeries() {
  prev = null;
  rx = [];
  tx = [];
  times = [];
  rates = [0, 0];
}
function apply(s) {
  if (!st || s.runtime.on !== live.on) resetSeries();
  if (!st || st.pad !== s.settings.pad) padded = s.settings.pad;
  state = s;
  st = s.settings;
  site = s.sites.list.find((entry) => entry.url === s.sites.active) || s.sites.list[0];
  live = s.runtime;
  profile = s.profiles.find((p) => p.id === st.active) || s.profiles[0];
  net = s.networks.find((n) => n.ip === st.ip);
  gateway = st.mode === 'gateway';
  device = Math.min(device, st.count - 1);
  document.documentElement.dataset.theme = st.theme;
  serial++;
}
async function change(op, data = null, note = '') {
  if (switching) return;
  if (live?.on && !['stop', 'theme', 'pad', 'pin', 'siteSave', 'siteRemove', 'siteSelect'].includes(op)) {
    toast('请先停止共享，再修改连接设置');
    return;
  }
  switching = op;
  document.body.setAttribute('aria-busy', 'true');
  if ($('#topActions')) $('#topActions').innerHTML = topActions();
  let ok = false;
  try {
    apply(await api(op, data));
    ok = true;
    if (['set', 'select', 'profile', 'delete', 'refresh', 'siteSave', 'siteRemove', 'siteSelect'].includes(op))
      lastCheck = null;
    if (op === 'set' || op === 'delete' || op === 'profile') closeOverlay();
    if (note) toast(note);
  } catch (e) {
    if ($('.form-error')) $('.form-error').textContent = e.message;
    else toast(e.message, true);
    if (op === 'start') {
      try {
        apply(await api('boot'));
      } catch {}
    }
  } finally {
    switching = '';
    document.body.removeAttribute('aria-busy');
    if (st) render();
    else
      $('#content').innerHTML =
        `<div class="notice">${icon('alert-circle')}${esc('未能读取配置，请重启 LinkShare。')}</div>`;
  }
  return ok;
}
async function tick() {
  if (polling || switching || !state) return;
  const was = serial;
  polling = true;
  try {
    const next = await api('tick');
    if (was !== serial || switching) return;
    if (next.on !== live.on) {
      apply(await api('boot'));
      render();
      return;
    }
    if (!next.on) {
      if (next.occupied !== state.occupied) {
        state.occupied = next.occupied;
        live = next;
        render();
      }
      return;
    }
    const now = performance.now();
    const delta = prev ? Math.max(0.2, (now - prev.now) / 1000) : Math.max(1, next.seconds);
    rates = ['down', 'up'].map((k) => Math.max(0, (next[k] - (prev?.[k] || 0)) / delta));
    prev = { now, ...next };
    live = next;
    times.push(now);
    rx.push(rates[0]);
    tx.push(rates[1]);
    while (times.length && now - times[0] > 60000) {
      times.shift();
      rx.shift();
      tx.shift();
    }
    updateLive();
  } catch (e) {
    toast(e.message, true);
  } finally {
    polling = false;
  }
}
function udpInfo() {
  const kind = live.on ? live.kind : lastCheck?.pid === profile.id ? lastCheck.kind : profile.kind;
  const mode = live.on
    ? live.udpMode
    : profile.udp === 'local' || kind === 'direct'
      ? 'local'
      : profile.udp === 'dns' || ['http', 'https'].includes(kind)
        ? 'dns'
        : kind === 'auto'
          ? 'auto'
          : 'socks5';
  return {
    kind,
    mode,
    label: { socks5: '代理转发', auto: '跟随出口', dns: '仅 DNS', local: '电脑网络' }[mode],
    desc: {
      socks5: 'SOCKS5 · 需节点支持',
      auto: '启动时识别协议',
      dns: 'DoH · 其他 UDP 停用',
      local: kind === 'direct' ? '使用系统路由' : '可能直连 · 含 DNS',
    }[mode],
  };
}
// Expanding on hover never changes the width available to the workspace.
// Only an explicit pin reserves more space. The keyboard follows the same rules.
const rail = $('#rail');
const isMac = () => state?.platform === 'macos';
const shortcut = () => (isMac() ? '⌘' : 'Ctrl');
let insideRail = false,
  focusRail = false,
  viaKeys = false,
  holdCompact = false,
  railTimer;
function syncRail() {
  const popInRail = $('#pop').childElementCount > 0 && popReturn && rail.contains(popReturn);
  const expanded = !!st?.pinned || (!holdCompact && !rail.inert && (insideRail || focusRail || popInRail));
  document.body.classList.toggle('pinned', !!st?.pinned);
  rail.classList.toggle('expanded', !!expanded);
  const toggle = rail.querySelector('[data-go="sidebar"]');
  if (toggle) toggle.setAttribute('aria-expanded', String(!!expanded));
}
function deferRail(delay = 0) {
  clearTimeout(railTimer);
  if (delay) railTimer = setTimeout(syncRail, delay);
  else syncRail();
}
rail.addEventListener('pointerenter', (e) => {
  if (e.pointerType === 'touch') return;
  insideRail = true;
  // Let the width transition handle motion. WebKit may throttle JS timers.
  if (!rail.inert) deferRail();
});
rail.addEventListener('pointerleave', () => {
  insideRail = false;
  holdCompact = false;
  deferRail();
});
document.addEventListener(
  'pointerdown',
  (e) => {
    viaKeys = false;
    focusRail = false;
    if (!rail.contains(e.target)) {
      insideRail = false;
      holdCompact = false;
      deferRail(100);
    }
  },
  true,
);
document.addEventListener(
  'keydown',
  (e) => {
    if (e.key === 'Tab') {
      viaKeys = true;
      holdCompact = false;
      // Some WebViews update activeElement without a focusin event while
      // the OS is switching active windows. Reconcile after native Tab moves.
      requestAnimationFrame(() => {
        if (viaKeys && !rail.inert) {
          focusRail = rail.contains(document.activeElement);
          deferRail(focusRail ? 0 : 90);
        }
      });
    }
  },
  true,
);
rail.addEventListener('focusin', () => {
  focusRail = viaKeys;
  if (focusRail) deferRail();
});
rail.addEventListener('focusout', (e) => {
  if (!rail.contains(e.relatedTarget)) {
    focusRail = false;
    deferRail(90);
  }
});
window.addEventListener('blur', () => {
  insideRail = focusRail = holdCompact = false;
  deferRail();
});
function renderRail() {
  const label = st.pinned ? '取消固定' : '固定侧栏';
  const before = document.activeElement?.closest('#rail [data-go]')?.dataset.go;
  const oldOffset = rail.querySelector('.profilelist')?.scrollTop || 0;
  rail.innerHTML = `<div class="rail-head">
      ${button('sidebar', `<span class="caption">${label}</span>${icon(st.pinned ? 'pinned-off' : 'pinned', 'pin-indicator')}`, st.pinned ? 'layout-sidebar-left-collapse' : 'layout-sidebar-left-expand', 'nav pin', label + '  ' + shortcut() + '+B', 'aria-pressed="' + st.pinned + '"')}
    </div>
    <div class="rail-group">
      ${button('commands', `<span class="caption">搜索命令</span><kbd>${shortcut()} K</kbd>`, 'search', 'nav search', '搜索命令')}
      ${Object.entries(nav)
        .map(([k, [name, i]]) =>
          button(
            'nav:' + k,
            `<span class="caption">${name}</span>` +
              (k === 'devices' ? `<span class="count" id="peerCount">${live.peers?.length || 0}</span>` : ''),
            i,
            'nav ' + (k === page ? 'selected' : ''),
            name,
            k === page ? 'aria-current="page"' : '',
          ),
        )
        .join('')}
    </div>
    <div class="rail-divider"><span>网络出口</span></div>
    <div class="profilelist rail-group">
      ${state.profiles
        .map(
          (p, i) => `<div class="profile-item ${i > 1 ? 'custom' : ''} ${p.id === st.active ? 'cur' : ''}">
        ${button('select:' + p.id, `<span class="caption ell">${esc(p.name)}</span>` + (p.id === st.active ? icon('check', 'mark') : ''), pIcon(p), 'nav', p.name + ' · ' + endpoint(p), 'aria-pressed="' + (p.id === st.active) + '"')}
        ${i > 1 ? button('more:' + p.id, '', 'dots', 'ic mini more', '管理 ' + p.name) : ''}
      </div>`,
        )
        .join('')}
      ${button('new', '<span class="caption">添加出口</span>', 'plus', 'nav dashed', '添加出口')}
    </div>
    <div class="sidebar-foot">${button('settings', '<span class="caption">连接设置</span>', 'settings', 'nav', '连接设置')}</div>`;
  // The expanded row supplies the label. Keep aria-label on icon-only items
  // and avoid native tooltips obscuring the adjacent navigation row.
  rail.querySelectorAll('button[title]').forEach((item) => item.removeAttribute('title'));
  rail.querySelector('.profilelist').scrollTop = oldOffset;
  syncRail();
  if (viaKeys && before)
    $$('#rail [data-go]')
      .find((b) => b.dataset.go === before)
      ?.focus({ preventScroll: true });
}
function render() {
  if (chart) {
    chart.destroy();
    chart = null;
  }
  document.documentElement.dataset.theme = st.theme;
  renderRail();
  $('#bar').innerHTML =
    `<span class="muted">工作区</span>${icon('chevron-right', 'crumb')}<span class="bar-page">${nav[page][0]}</span>${blank}
    <div class="row">
    ${ib('refresh', 'refresh', '刷新网卡和系统代理')}
    ${ib('theme', st.theme === 'dark' ? 'sun' : 'moon', '切换明暗外观')}
    ${ib('help', 'help', '使用帮助  F1')}</div>`;
  $('#content').innerHTML =
    `<div class="between heading"><div class="row"><h1>${page === 'home' ? '网络共享' : nav[page][0]}</h1>${page === 'home' ? `<span class="flag ${live.on ? 'ok' : ''}"><span class="dot ${live.on ? 'on' : ''}"></span>${live.on ? '共享中' : '未启动'}</span>` : ''}</div><div class="row" id="topActions">${topActions()}</div></div>
      <div id="notices">${notices()}</div>${page === 'home' ? overview() : page === 'devices' ? devices() : checks()}`;
  if (page === 'home') makeChart();
  updateLive();
}
function canStart() {
  return net && (!gateway || (state.plan && state.hasDriver && !state.occupied));
}
function topActions() {
  const busy = switching === 'start' || switching === 'stop';
  return `<div class="test row">${button('check', checking ? '检测中' : '检测网络', checking ? 'refresh' : 'activity', 'btn', '检测 ' + site.name + ' · ' + site.url, checking || switching ? 'disabled' : '')}${button('site', '', 'chevron-down', 'btn', '选择或添加检测网站', checking || switching ? 'disabled' : 'aria-haspopup="dialog"')}</div>
     ${button(live.on ? 'stop' : 'start', busy ? (live.on ? '停止中' : '启动中') : live.on ? '停止共享' : '开始共享', busy ? 'refresh' : live.on ? 'player-stop' : 'player-play', 'btn ' + (live.on ? 'stop' : 'primary'), live.on ? '停止共享  ' + shortcut() + ' + Enter' : '开始共享  ' + shortcut() + ' + Enter', switching || (!live.on && !canStart()) ? 'disabled' : '')}`.replaceAll(
    'icon-tabler-refresh',
    'icon-tabler-refresh spin',
  );
}
function notices() {
  let out = '';
  const msg =
    state.notice ||
    (!net
      ? '未找到局域网网卡。请先连接家庭网络，再刷新网卡。'
      : gateway && !live.on
        ? !state.hasDriver
          ? state.platform === 'windows'
            ? '网关需要 Npcap，可先使用混合代理。'
            : '网关需要已安装的 pcap2socks 和 libpcap，可先使用混合代理。'
          : state.occupied
            ? '已有网关在运行。请先在旧版中停止共享，或使用混合代理。'
            : !state.plan
              ? '网关地址与本机网段冲突，请改用混合代理。'
              : ''
        : '');
  if (msg)
    out = `<div class="notice">${icon('alert-circle')}<span class="fill">${esc(msg)}</span>${button('refresh', '刷新')}</div>`;
  const r = lastCheck;
  if (r && page !== 'checks' && r.pid === st.active) {
    const pass = r.web != null && r.dns != null;
    out += `<div class="notice ${pass ? 'success' : ''}" data-report="1">${icon(pass ? 'circle-check' : 'alert-circle')}<span class="fill result-body" title="${esc(r.url)}"><strong>${esc(r.label)}</strong> &nbsp; · &nbsp; HTTPS ${ms(r.web)}${r.web != null && r.status ? ' (' + httpInfo(r) + ')' : ''} &nbsp; · &nbsp; ${r.udpMode === 'dns' ? 'DoH' : 'DNS'} ${ms(r.dns)}${r.problem ? '<br>' + esc(r.problem) : ''}</span>${button('nav:checks', '查看记录')}${ib('dismiss', 'x', '关闭检测结果', true)}</div>`;
  }
  if (live.on && live.last && page === 'home')
    out += `<div class="notice">${icon('alert-triangle')}<span class="fill">最近一次错误 &nbsp; ${esc(live.last)}</span>${button('nav:devices', '查看统计')}</div>`;
  return out;
}
function configBox(label, title, desc, i, go, tint = false) {
  return `<div><span class="sq ${tint ? 'tint' : ''}">${icon(i)}</span><div class="fill"><small>${label}</small>${go ? button(go, `<span class="ell">${esc(title)}</span>` + icon('chevron-down'), '', '', title + ' · ' + desc) : `<div class="val ell">${esc(title)}</div>`}<small title="${esc(desc)}">${esc(desc)}</small></div></div>`;
}
function configFields() {
  const udp = udpInfo();
  return `${configBox('网络出口', profile.name, endpoint(profile), pIcon(profile), 'profiles', true)}
    ${configBox('局域网网卡', net?.name || '选择网卡', net?.ip || '尚未连接', net?.wifi ? 'wifi' : 'router', 'networks')}
    ${configBox('UDP 策略', udp.label, udp.desc, 'route', 'udp')}`;
}
function overview() {
  return `<div class="config">${configFields()}</div>
    <section class="section traffic-panel"><div class="row traffic-top"><h2>${icon('activity')}实时流量</h2><small>最近 60 秒</small>${blank}<div id="speeds" class="row" style="gap:19px"></div></div>
    <div class="chart"><canvas id="traffic" aria-label="最近 60 秒的下载和上传速率"></canvas><div class="emptyhint"></div></div></section>
    <section class="detail"><div class="between"><h2>${icon('devices')}设备接入</h2><div class="segmented" role="group" aria-label="接入方式">
    ${button('mode:gateway', '网关模式', 'router', gateway ? 'selected' : '', '设备手动填写 IP 和网关，适合游戏主机', 'aria-pressed="' + gateway + '"')}
    ${button('mode:mixed', '混合代理', 'arrows-exchange', !gateway ? 'selected' : '', '设备手动填写代理地址和端口', 'aria-pressed="' + !gateway + '"')}</div></div>
    <div id="params">${parameters()}</div></section>`;
}
function rows() {
  const display = (addr) =>
    padded && addr
      ? addr
          .split('.')
          .map((q) => q.padStart(3, '0'))
          .join('.')
      : addr || '—';
  return gateway
    ? [
        ['IP 地址', display(state.plan?.devices[device])],
        ['子网掩码', display('255.255.255.0')],
        ['网关', display(state.plan?.router)],
        ['首选 DNS', display('1.1.1.1')],
        ['备用 DNS', display('8.8.8.8')],
        ['代理服务器', '关闭', true],
      ]
    : [
        ['服务器地址', st.ip || '—'],
        ['端口', String(st.port)],
        ['代理协议', 'HTTP / SOCKS5', true],
      ];
}
function parameters() {
  return `<div class="row paramtop">${gateway ? (st.count > 1 ? button('device', '设备 ' + (device + 1) + icon('chevron-down'), '', 'disclosure') : '<span class="small muted">手动设置 IP 和 DNS</span>') : '<small>在设备上手动设定代理</small>'}
    ${blank}${gateway ? `<button type="button" class="switch" role="switch" aria-checked="${padded}" data-go="pad">三位显示<i></i></button><span class="sep"></span>` : ''}
    ${button('copy:all', '复制全部', 'copy', 'disclosure')}</div>
    <div class="grid">${rows()
      .map(
        ([name, value, plain], i) =>
          `<div class="data"><small>${name}</small><span class="value ${plain ? 'plain' : ''}">${esc(value)}</span>${button('copy:' + i, '', 'copy', 'ic mini copy', '复制' + name)}</div>`,
      )
      .join('')}</div>
    <div class="row hint">${icon('info-circle')}<span class="fill">${gateway ? '设备和电脑连接同一局域网，按上方参数手动设置。' + (st.count > 1 ? '每台设备使用不同的 IP。' : '') : '仅使用代理的应用会经过电脑。' + (st.pins ? '已限定接入 IP。' : '仅在可信网络开启，建议在连接设置中限制 IP。')}</span>
    ${button('help', '设置指南' + icon('chevron-right'), '', 'link')}</div>`;
}
function speed(label, n, i, cls) {
  const [a, b] = size(n);
  return `<div class="speed">${icon(i, cls)}<small>${label}</small><span class="rate">${a} <span class="unit">${b}/s</span></span></div>`;
}
function updateLive() {
  $('#status').innerHTML =
    `<span class="dot ${live.on ? 'on' : ''}"></span>${live.on ? elapsed(live.seconds) + '<span class="sep"></span>' + protocols[live.kind] : net ? '局域网已连接' : '无局域网'}<span class="sep"></span>${live.on ? live.active + ' 个连接' : esc(net?.name || '选择网卡') + ' · ' + esc(st.ip || '—')}
    ${blank}${live.on ? icon('arrow-down') + amount(live.down) + '&nbsp; ' + icon('arrow-up') + amount(live.up) : icon('devices') + st.count + ' 台设备上限'}<span class="sep"></span>${icon('keyboard')}${shortcut()} + Enter ${live.on ? '停止' : '启动'}`;
  $('#peerCount').textContent = live.peers?.length || '0';
  if (page === 'home') {
    $('#speeds').innerHTML =
      speed('下载', rates[0], 'arrow-down', 'rx') + speed('上传', rates[1], 'arrow-up', 'tx');
    $('.emptyhint').hidden = !!(live.up || live.down);
    $('.emptyhint').textContent = live.on ? '等待设备流量' : '开始共享后显示流量';
    if (chart) {
      const now = performance.now();
      const samples = (list) =>
        list.map((y, i) => ({ x: Math.max(-60, Math.min(0, (times[i] - now) / 1000)), y }));
      chart.data.datasets[0].data = samples(rx);
      chart.data.datasets[1].data = samples(tx);
      chart.update('none');
    }
    if (live.last) $('#notices').innerHTML = notices();
  } else if (page === 'devices' && live.on) {
    $('#deviceStats').innerHTML = stats();
    $('#clients').innerHTML = clients();
  }
}
function makeChart() {
  const css = getComputedStyle($('.traffic-panel')),
    c = (k) => css.getPropertyValue('--' + k).trim();
  const font = { family: '"Link Inter", "Link SC", "Noto Sans SC", sans-serif', size: 11 };
  const lines = ['rx', 'tx'].map((v, i) => ({
    label: i ? '上传' : '下载',
    data: [],
    borderColor: c(v),
    backgroundColor: c(v) + '14',
    fill: true,
    borderWidth: 1.7,
    pointRadius: 0,
    pointHoverRadius: 3,
    tension: 0.18,
    cubicInterpolationMode: 'monotone',
    clip: 4,
  }));
  chart = new Chart($('#traffic'), {
    type: 'line',
    data: { datasets: lines },
    options: {
      animation: false,
      maintainAspectRatio: false,
      normalized: true,
      parsing: false,
      interaction: { mode: 'index', intersect: false },
      layout: { padding: { top: 3, right: 6 } },
      scales: {
        y: {
          type: 'linear',
          beginAtZero: true,
          suggestedMax: 1000,
          border: { display: false },
          grid: { color: c('grid'), drawTicks: false },
          ticks: {
            font,
            color: c('tick'),
            padding: 6,
            maxTicksLimit: 4,
            callback: (v) => (v === 0 ? '0' : amount(v) + '/s'),
          },
        },
        x: {
          type: 'linear',
          min: -60,
          max: 0,
          border: { display: false },
          grid: { display: false },
          ticks: {
            font,
            color: c('tick'),
            stepSize: 10,
            padding: 0,
            callback: (n) => (n === 0 ? '现在' : n + 's'),
          },
        },
      },
      plugins: {
        legend: { display: false },
        tooltip: {
          enabled: true,
          displayColors: true,
          callbacks: {
            title: (rows) => Math.round(-rows[0].parsed.x) + ' 秒前',
            label: (q) => ' ' + q.dataset.label + '  ' + amount(q.parsed.y) + '/s',
          },
        },
      },
    },
  });
}
function stats() {
  return [
    ['本次接入', (live.peers?.length || 0) + ' / ' + st.count],
    ['TCP 连接', live.tcp || 0],
    ['UDP 发出', live.udp || 0],
    ['UDP 拦截', live.blocked || 0],
    ['转发错误', live.errors || 0],
  ]
    .map(([name, v]) => `<div><small>${name}</small><b>${v}</b></div>`)
    .join('');
}
function clients() {
  const peers = live.peers || [],
    allowed = st.pins.split(/[,， ;]+/).filter(Boolean);
  const list = gateway ? state.plan?.devices || [] : allowed.length ? allowed : peers;
  if (!list.length)
    return `<div class="empty"><span class="sq">${icon('devices')}</span><h2>尚无接入记录</h2>在设备上配置代理并发起连接后，会在这里显示 IP 地址。${button('nav:home', '查看接入参数', 'arrow-right', 'btn')}</div>`;
  return `<table class="table"><thead><tr><th>设备</th><th style="width:28%">IP 地址</th><th>方式</th><th>本次共享</th><th style="width:86px"></th></tr></thead><tbody>
    ${list.map((ip, i) => `<tr><td>${icon(gateway ? 'device-gamepad-2' : 'device-mobile')} &nbsp; 设备 ${i + 1}</td><td class="mono">${esc(ip)}</td><td>${gateway ? '手动网关' : '混合代理'}</td><td><span class="flag ${peers.includes(ip) ? 'ok' : ''}">${peers.includes(ip) ? '已接入' : live.on ? '等待接入' : '未启动'}</span></td><td>${button(gateway ? 'show:' + i : 'copyip:' + ip, gateway ? '查看参数' : '复制 IP', '', 'link')}</td></tr>`).join('')}
    </tbody></table>`;
}
function devices() {
  return `<div id="deviceStats" class="statline">${stats()}</div>
    <div class="between section"><h2>${gateway ? '已分配地址' : '设备列表'}</h2>${button('settings', '接入设置', 'adjustments-horizontal', 'btn')}</div><div id="clients">${clients()}</div>
    <div class="row hint">${icon('info-circle')}<span>仅记录本次共享期间见过的设备，断开后仍保留到停止共享。${gateway ? '每台设备需要单独的 IP。' : '未指定 IP 时，按首次接入顺序占用名额。'}</span></div>
    ${live.last ? `<div class="notice info">${icon('alert-circle')}最近一次错误 &nbsp; ${esc(live.last)}</div>` : ''}`;
}
const siteHost = (entry) => new URL(entry.url).hostname;
const siteAddress = (entry) => {
  const { hostname, pathname } = new URL(entry.url);
  return hostname + (pathname === '/' ? '' : pathname);
};
function sitePicker() {
  if (switching || checking) return;
  modal(
    `<section id="sites" class="panel" role="dialog" aria-modal="true" aria-label="选择检测网站">
      <div class="mhead"><h2>选择检测网站</h2>${blank}
        ${button('addSite', '添加网站', 'plus', 'btn primary')}
        ${ib('close', 'x', '关闭  Esc')}</div>
      <div class="site-filter">${icon('search')}<input id="siteSearch" type="search" autocomplete="off" spellcheck="false" aria-label="搜索网站" placeholder="搜索名称或域名"></div>
      <div class="site-list"></div>
      <div class="site-foot row">${icon('activity')}点选网站立即检测${blank}<kbd>↑</kbd><kbd>↓</kbd> 选择 <kbd>Enter</kbd> 检测</div>
    </section>`,
    '#siteSearch',
  );
  const search = $('#siteSearch'),
    list = $('#sites .site-list');
  const groups = [
    ['custom', '我的网站', 'link'],
    ['game', '游戏服务', 'device-gamepad-2'],
    ['general', '通用网站', 'world'],
  ];
  const refreshSites = () => {
    const query = search.value.trim().toLowerCase();
    list.innerHTML =
      groups
        .map(([group, title, symbol]) => {
          const items = state.sites.list
            .map((s, index) => {
              if (s.group !== group || !(s.name + ' ' + s.url).toLowerCase().includes(query)) return '';
              const active = s.url === site.url,
                address = siteAddress(s);
              return `<div class="site-entry ${active ? 'current' : ''} ${group}">
          ${button(
            'test:' + index,
            `<span class="site-icon">${icon(symbol)}</span><span class="site-title ell">${esc(s.name)}</span>
            <span class="site-address ell">${esc(s.group === 'custom' ? address : siteHost(s))}</span>${active ? icon('check') : ''}`,
            '',
            'site-choice',
            '',
            `title="${esc(s.url)}" aria-label="${esc(s.name)}，${esc(address)}" ${active ? 'aria-current="true"' : ''}`,
          )}
          ${group === 'custom' ? ib('editSite:' + index, 'pencil', '编辑 ' + s.name) + ib('removeSite:' + index, 'trash', '删除 ' + s.name) : ''}
        </div>`;
            })
            .join('');
          return items ? `<h3>${title}</h3>${items}` : '';
        })
        .join('') ||
      `<div class="no-sites">没有匹配的网站${button('addSite', '添加网站', 'plus', 'link')}</div>`;
    list.scrollTop = 0;
  };
  search.oninput = refreshSites;
  refreshSites();
  $('#sites').onkeydown = (e) => {
    if (e.isComposing) return;
    const rows = $$('#sites .site-choice');
    if (!rows.length) return;
    if (e.key === 'Enter' && e.target === search) {
      e.preventDefault();
      rows[0].click();
    }
    if (['ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      const i = rows.indexOf(document.activeElement);
      const next =
        i < 0
          ? e.key === 'ArrowDown'
            ? 0
            : rows.length - 1
          : (i + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
      rows[next].focus({ preventScroll: true });
      rows[next].scrollIntoView({ block: 'nearest' });
    }
  };
}
function siteEditor(entry) {
  const editing = !!entry;
  const value = $('#siteSearch')?.value.trim() || '';
  const prefill = value.includes('.') && !/[\s?#@]/.test(value) ? value : '';
  const label = entry && entry.name !== siteHost(entry) ? entry.name : '';
  panel(
    editing ? '编辑检测网站' : '添加检测网站',
    field(
      'url',
      '网站地址',
      input(
        'url',
        entry?.url || prefill,
        '例如 www.nintendo.com/us/store/games/',
        'maxlength="1024" required inputmode="url" autocapitalize="none"',
      ),
      '填写公网域名或 HTTPS 网址，可保留路径。请去掉账号、密码、问号参数和 # 片段。',
    ) +
      field(
        'label',
        '显示名称 <span class="note">可选</span>',
        input('label', label, '不填则显示域名', 'maxlength="40"'),
      ) +
      `<div class="hint-block">${icon('shield-check', 'tiny')} 保存后会选中该网站。点击检测时才会请求网页并查询 DNS。</div>`,
    editing ? '保存并选中' : '添加并选中',
    button('site', '返回列表', 'chevron-left', 'link'),
    '#f-url',
    'siteForm',
  );
  const form = $('#siteForm');
  form.onsubmit = async (e) => {
    e.preventDefault();
    const ok = await change('siteSave', {
      prior: entry?.url || '',
      url: $('#f-url').value,
      name: $('#f-label').value,
    });
    if (ok) {
      closeOverlay();
      toast('已选中 ' + site.name + '，点击「检测网络」开始检测');
    }
  };
}
function removeSiteDialog(index) {
  const entry = state.sites.list[index];
  if (entry?.group !== 'custom') return;
  modal(
    `<section class="modal" role="dialog" aria-modal="true" aria-label="删除检测网站">
       <h2>删除检测网站？</h2>
       <p>确定从列表移除“${esc(entry.name)}”？${entry.url === site.url ? '移除后将选中 Apple。' : ''}已有检测记录会保留。</p>
       <div class="row">${blank}${button('site', '取消', '', 'btn')}${button('deleteSite:' + index, '删除网站', '', 'btn red')}</div>
     </section>`,
    '.modal button',
  );
}
async function chooseAndTest(entry) {
  if (!entry || switching || checking) return;
  if (entry.url !== site.url && !(await change('siteSelect', entry.url))) return;
  closeOverlay();
  await runCheck();
}
const httpInfo = (r) =>
  r.status ? 'HTTP ' + r.status + (r.status >= 300 && r.status < 400 ? ' · 重定向' : '') : '';
function checks() {
  return `<div class="between check-tools"><button type="button" class="disclosure" data-go="site" title="${esc(site.url)}" ${checking ? 'disabled' : ''}>${icon('world')}<span class="ell">${esc(site.name)}</span>${icon('chevron-down')}</button>
    ${blank}${button('addSite', '添加网站', 'plus', 'disclosure', '', checking ? 'disabled' : '')}${button('clear', '清空记录', 'trash', 'disclosure', '', historyList.length ? '' : 'disabled')}</div>
    ${
      historyList.length
        ? `<table class="table check-history"><thead><tr><th style="width:14%">时间</th><th style="width:20%">网络出口</th><th style="width:32%">网站</th><th style="width:19%">HTTPS</th><th>DNS</th></tr></thead><tbody>${historyList
            .map(
              (r) => `<tr><td>${esc(r.time)}</td>
        <td class="ell" title="${esc(r.name)}">${esc(r.name)}<small>${protocols[r.kind] || '—'}</small></td>
        <td class="ell" title="${esc(r.url)}">${esc(r.label)}<small class="ell">${esc(r.site)}</small></td>
        <td class="${r.web == null ? 'warn' : 'ok'}">${ms(r.web)}<small>${httpInfo(r)}</small></td>
        <td class="${r.dns == null ? 'warn' : 'ok'}">${ms(r.dns)}<small>${r.udpMode === 'dns' ? 'DoH' : r.udpMode === 'local' ? '电脑 UDP' : '代理 UDP'}</small></td></tr>${r.problem ? `<tr class="problem"><td colspan="5">${esc(r.problem)}</td></tr>` : ''}`,
            )
            .join(
              '',
            )}</tbody></table><p class="hint">记录保留本次打开期间的最近 30 次检测。HTTPS 计时到首次响应，不跟随重定向。DNS 查询所选网站的域名。</p>`
        : `<div class="empty"><span class="sq">${icon('activity')}</span><h2>还没有检测记录</h2><p class="ell">当前网站为 ${esc(siteHost(site))}，你可以切换或添加检测网站。</p>${button('check', checking ? '检测中' : '检测当前出口', 'activity', 'btn', site.url, checking ? 'disabled' : '')}</div>`
    }`;
}

async function runCheck() {
  if (checking || switching) return;
  clearTimeout(toastTimer);
  $('#toast').replaceChildren();
  checking = true;
  lastCheck = null;
  const dest = site.url,
    record = {
      pid: profile.id,
      name: profile.name,
      label: site.name,
      url: dest,
      site: siteHost(site),
      kind: profile.kind,
      udpMode: udpInfo().mode,
    };
  render();
  try {
    Object.assign(record, await api('check', dest));
  } catch (e) {
    record.problem = e.message;
  }
  record.time = new Date().toTimeString().slice(0, 8);
  checking = false;
  historyList.unshift(record);
  historyList.length = Math.min(30, historyList.length);
  if (record.pid === profile.id && record.url === site.url) lastCheck = record;
  if (page === 'checks') render();
  else {
    $('#notices').innerHTML = notices();
    $('#topActions').innerHTML = topActions();
    if (page === 'home') $('.config').innerHTML = configFields();
  }
}
function copyValue(text) {
  const area = document.createElement('textarea');
  area.style = 'position:fixed;top:0;left:-8000px';
  area.value = text;
  document.body.append(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand('copy');
  } catch {
  } finally {
    area.remove();
  }
  if (ok) {
    toast('已复制到剪贴板');
    return;
  }
  if (navigator.clipboard)
    navigator.clipboard.writeText(text).then(
      () => toast('已复制到剪贴板'),
      () => toast('复制失败，请选中地址手动复制', true),
    );
  else toast('复制失败，请选中地址手动复制', true);
}
function option(go, name, i, sel = false, desc = '', cls = '') {
  return button(
    go,
    `<span class="fill ell">${esc(name)}${desc ? '<small>' + esc(desc) + '</small>' : ''}</span>${sel ? icon('check') : ''}`,
    i,
    'option ' + cls + (sel ? ' sel' : ''),
    '',
    'role="menuitem"',
  );
}
function hidePop(restore = false) {
  $('#pop').replaceChildren();
  if (restore && popReturn?.isConnected) popReturn.focus();
  deferRail(85);
}
function menu(el, html) {
  popReturn = el;
  const node = $('#pop');
  node.innerHTML = html;
  node.setAttribute('role', 'menu');
  const r = el.getBoundingClientRect(),
    w = node.offsetWidth,
    h = node.offsetHeight;
  node.style.left = Math.max(8, Math.min(innerWidth - w - 10, r.left)) + 'px';
  node.style.top = (r.bottom + 6 + h < innerHeight ? r.bottom + 5 : Math.max(8, r.top - h - 5)) + 'px';
  (node.querySelector('.sel') || node.querySelector('button'))?.focus({ preventScroll: true });
}
function modal(html, first) {
  hidePop();
  if (!$('#overlay').childElementCount) focusReturn = document.activeElement;
  $('#overlay').innerHTML = html;
  $('#rail').inert = $('main').inert = true;
  insideRail = focusRail = false;
  deferRail();
  $(first)?.focus({ preventScroll: true });
}
function closeOverlay() {
  $('#overlay').replaceChildren();
  $('#rail').inert = $('main').inert = false;
  if (focusReturn?.isConnected) focusReturn.focus({ preventScroll: true });
  focusReturn = null;
}
function panel(title, body, save = '', extra = '', first = '.panel', id = 'edit') {
  const footer = save
    ? `<div class="form-error" role="alert"></div><div class="row foot">${extra}${blank}${button('close', '取消', '', 'btn')}<button class="btn primary" type="submit">${save}</button></div>`
    : '';
  modal(
    `<section class="panel" tabindex="-1" role="dialog" aria-modal="true" aria-label="${esc(title)}">
      <div class="mhead"><h2>${esc(title)}</h2>${ib('close', 'x', '关闭  Esc')}</div>
      ${save ? `<form id="${id}" autocomplete="off"><div class="inner">${body}</div>${footer}</form>` : `<div class="inner help">${body}</div>`}</section>`,
    first,
  );
}
const field = (key, name, element, hint = '') =>
  `<div class="field"><label for="f-${key}">${name}</label>${element}${hint ? `<small>${hint}</small>` : ''}</div>`;
const input = (key, val, placeholder = '', args = '') =>
  `<input name="${key}" id="f-${key}" value="${esc(val)}" placeholder="${esc(placeholder)}" autocomplete="off" spellcheck="false" ${args}>`;
const select = (key, options, chosen) =>
  `<select id="f-${key}" name="${key}">${options.map(([id, label]) => `<option value="${esc(id)}" ${id == chosen ? 'selected' : ''}>${esc(label)}</option>`).join('')}</select>`;
function profilePanel(id = '', fromAuto = false) {
  if (live.on) {
    toast('请先停止共享，再编辑网络出口');
    return;
  }
  const old = state.profiles.find((p) => p.id === id);
  const p = old || {
    id: '',
    name: fromAuto ? '本机代理' : '',
    kind: fromAuto && udpInfo().kind !== 'auto' ? udpInfo().kind : 'socks5',
    host: fromAuto ? profile.host : '127.0.0.1',
    port: fromAuto ? profile.port : 7890,
    user: '',
    udp: 'follow',
  };
  panel(
    old ? '编辑出口' : '添加出口',
    `<div class="fieldset topfields">${field('name', '出口名称', input('name', p.name, '例如 家庭代理', 'required maxlength="36"'))}
    ${field(
      'kind',
      '代理协议',
      select(
        'kind',
        [
          ['socks5', 'SOCKS5'],
          ['http', 'HTTP CONNECT'],
          ['https', 'HTTPS CONNECT'],
        ],
        p.kind,
      ),
    )}</div>` +
      `<div class="fieldset">${field('host', '服务器地址 <span class="note">可粘贴代理链接</span>', input('host', p.host, 'IP 或主机名', 'required maxlength="253"'))}${field('port', '端口', input('port', p.port, '', 'required type="number" min="1" max="65535"'))}</div>` +
      `<div class="fieldset auth">${field('user', '用户名', input('user', p.user, '可选', 'maxlength="255"'))}${field('password', '密码', `<div class="secret">${input('password', '', p.hasPassword ? '留空保留原密码' : '可选', 'type="password" maxlength="255"')}${ib('reveal', 'eye', '显示密码', true)}</div>`)}</div>` +
      field(
        'udp',
        'UDP 策略',
        select(
          'udp',
          [
            ['follow', '跟随出口协议'],
            ['dns', '兼容模式 · 仅 DNS 经代理'],
            ['local', '电脑网络 · UDP 可能直连'],
          ],
          p.udp,
        ),
        '<span id="policy"></span>',
      ) +
      `<div class="hint-block">${icon('shield-lock', 'tiny')} &nbsp; ${state.platform === 'windows' ? '配置使用当前 Windows 账户加密保存。' : '带账号的代理仅本次打开期间有效，其他设置保存在本机。'}HTTP 和 SOCKS5 用户认证可能明文发送，请使用可信代理。${p.hasPassword ? '更换地址、端口、协议或用户名时，请重新填写密码。清空用户名及密码可移除认证。' : ''}</div>`,
    old ? '保存并使用' : '添加并使用',
    old ? button('remove:' + id, '删除', 'trash', 'danger') : '',
    '#f-name',
  );
  function explain() {
    const c = $('#f-kind').value,
      u = $('#f-udp').value;
    $('#policy').textContent =
      u === 'local'
        ? '所有 UDP 和 DNS 均交给电脑网络，可能绕过代理。'
        : u === 'dns' || c !== 'socks5'
          ? 'TCP 走代理。发往 1.1.1.1 和 8.8.8.8 的 DNS 查询转为 DoH，其他 UDP 停用。'
          : 'TCP 和 UDP 都通过代理。游戏联机需要代理和节点均支持 UDP。';
  }
  $('#f-kind').onchange = $('#f-udp').onchange = explain;
  explain();
  $('#f-host').addEventListener('paste', (event) => {
    const text = event.clipboardData.getData('text/plain').trim();
    if (!text.includes('://') && !/^[\w.-]+:\d+$/.test(text)) return;
    event.preventDefault();
    try {
      const scheme = text.includes('://') ? text.split('://')[0].toLowerCase() : $('#f-kind').value;
      const type = scheme === 'socks5h' ? 'socks5' : scheme;
      if (!['http', 'https', 'socks5'].includes(type)) throw Error();
      const url = new URL(text.includes('://') ? text : scheme + '://' + text);
      if (
        !url.hostname ||
        url.search ||
        url.hash ||
        url.hostname.includes(':') ||
        !['', '/'].includes(url.pathname)
      )
        throw Error();
      const port = url.port || (type === 'https' ? '443' : type === 'http' ? '80' : '1080');
      const username = decodeURIComponent(url.username),
        pass = decodeURIComponent(url.password);
      $('#f-kind').value = type;
      $('#f-host').value = url.hostname;
      $('#f-port').value = port;
      $('#f-user').value = username;
      $('#f-password').value = pass;
      if (!$('#f-name').value.trim()) $('#f-name').value = url.hostname.slice(0, 36);
      $('.form-error').textContent = '';
      explain();
      toast('已识别代理链接，请核对后保存');
    } catch {
      $('.form-error').textContent =
        '请粘贴单个 SOCKS5、HTTP 或 HTTPS 代理地址。订阅链接需在代理客户端中使用。';
    }
  });
  $('#edit').onsubmit = (e) => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(e.currentTarget));
    v.port = +v.port;
    v.id = p.id;
    change('profile', v, '已选择 ' + v.name);
  };
}
function settings() {
  panel(
    '连接设置',
    field(
      'ip',
      '局域网网卡',
      select(
        'ip',
        state.networks.map((n) => [n.ip, n.name + ' · ' + n.ip + (n.virtual_card ? '（虚拟）' : '')]),
        st.ip,
      ),
      '请选择与设备连接同一路由器的网卡。',
    ) +
      field(
        'mode',
        '接入方式',
        select(
          'mode',
          [
            ['gateway', '网关模式 · 手动 IP 和 DNS'],
            ['mixed', '混合代理 · HTTP / SOCKS5'],
          ],
          st.mode,
        ),
      ) +
      field(
        'count',
        '设备上限',
        select(
          'count',
          [1, 2, 4, 8].map((n) => [n, n + ' 台设备']),
          st.count,
        ),
        '<span id="countNote"></span>',
      ) +
      `<div id="mixedCfg">${field('port', '共享端口', input('port', st.port, '', 'required type="number" min="1024" max="65535"'))}${field('pins', '允许接入的设备 IP', input('pins', st.pins, '可选，多个地址用逗号隔开', 'maxlength="256"'), '填设备当前的局域网 IPv4。留空时，同网段的设备按接入顺序占用名额，停止共享后重置。')}</div>
    <div id="gwCfg" class="notice info">${icon('info-circle')}<div>网关运行时，请保持电脑唤醒。关闭共享后，在设备端将 IP 和 DNS 改回自动获取。</div></div>
    ${live.on ? '<div class="notice">停止共享后才能更改连接设置。</div>' : ''}`,
    '保存设置',
    '',
    '.panel',
    'preferences',
  );
  const refresh = () => {
    const gw = $('#f-mode').value === 'gateway';
    $('#mixedCfg').hidden = gw;
    $('#gwCfg').hidden = !gw;
    $('#countNote').textContent = gw
      ? '修改台数可能会改变分配的 IP，请按新参数逐台设置。'
      : '仅允许所选网卡同网段的设备接入。';
  };
  $('#f-mode').onchange = refresh;
  refresh();
  if (live.on)
    $$('#preferences select,#preferences input,#preferences button[type="submit"]').forEach(
      (e) => (e.disabled = true),
    );
  $('#preferences').onsubmit = (e) => {
    e.preventDefault();
    const v = Object.fromEntries(new FormData(e.currentTarget));
    v.port = +v.port;
    v.count = +v.count;
    change('set', { ...st, ...v }, '连接设置已保存');
  };
}
function removeProfile(id) {
  const p = state.profiles.find((x) => x.id === id);
  modal(
    `<section class="modal" role="dialog" aria-modal="true" aria-label="删除出口"><h2>删除网络出口？</h2><p>将从这台电脑移除“${esc(p.name)}”的地址和认证信息。</p><div class="row">${blank}${button('close', '取消', '', 'btn')}${button('delete:' + id, '删除出口', '', 'btn red')}</div></section>`,
    '.modal button',
  );
}
function help() {
  panel(
    '使用指南',
    `<h3>先选网络出口</h3>
    <p>第一个出口会读取${state.platform === 'windows' ? 'Windows 的静态代理设置' : '系统代理环境变量'}，未找到时尝试本机 7890 端口。使用其他端口或远程服务时，点“添加出口”输入 SOCKS5、HTTP 或 HTTPS 代理。</p>
    <p>“电脑网络”使用本机的实际路由，适合已开启全局 VPN 或 TUN 的电脑。分流规则可能让部分流量直接连接。</p>
    <div class="section"><h3>检测网站</h3>
    <p>点“检测网络”右侧箭头，选择网站会立即检测，下一次默认沿用。点“添加网站”可保存常用域名或 HTTPS 路径。自定义网站旁的铅笔和垃圾桶可以编辑或移除网站。</p>
    <p>HTTPS 只读取首次响应，不跟随重定向。DNS 查询同一域名的 IPv4 地址。Nintendo eShop 使用港区公开商品页，检测结果仅代表电脑出口能否访问该页。主机登录、下载和联机仍需在设备上验证。</p></div>
    <div class="section"><h3>游戏主机和其他设备</h3>
    <p>1. 电脑与设备接入同一家庭网络，选择局域网网卡，检测网络后开始共享。</p>
    <p>2. 在 Switch 的互联网设置中选中当前网络，进入“更改设置”。把 IP 和 DNS 改为手动，按首页填入全部地址，代理服务器保持关闭。其他设备也能使用此方法。</p>
    <p>3. 多台设备需要先在连接设置调整台数。给每台选择不同的 IP。若路由器启动了访客网络隔离，设备可能无法接入。</p>
    <p>4. 停止共享或关闭应用后，设备的 IP 和 DNS 改回自动获取。</p></div>
    <div class="section"><h3>混合代理</h3><p>设备上保留自动 IP，手动填写电脑地址和共享端口即可。仅支持代理的应用会使用它。混合端口没有密码，请只在可信家庭网络上使用，建议限制允许接入的设备 IP。</p></div>
    <div class="section"><h3>UDP 与游戏联机</h3>
    <p>网关支持 IPv4 的 TCP 和 UDP。游戏联机推荐支持 UDP 的 SOCKS5 或电脑网络。普通 HTTP 和 HTTPS 代理默认仅转发 TCP 以及指定 DNS 查询。使用“电脑网络”处理 UDP 时可能直连。</p>
    <p>网络检测仅验证电脑侧出口。转发速度、延迟和 NAT 类型取决于线路、代理和路由器。共享时保持应用打开，电脑不要休眠。</p></div>
    <div class="section"><h3>侧栏与键盘操作</h3><p>移入左侧图标栏可查看名称，移出后自动收起。点击左上角的侧栏按钮可固定展开，再点击一次恢复自动收起。</p><p><kbd>${shortcut()} K</kbd> 搜索命令　<kbd>${shortcut()} B</kbd> 固定或收起侧栏</p><p><kbd>${shortcut()} Enter</kbd> 开始或停止　<kbd>Esc</kbd> 返回</p></div>
    <div class="hint-block">2.2.0 · Rust / Tauri 2<br>网关组件 pcap2socks · ${state.platform === 'windows' ? 'Npcap' : 'libpcap'}<br>图标 Tabler Icons · 图表 Chart.js</div>`,
  );
}
function commandPalette() {
  const commands = [
    [
      live.on ? 'stop' : 'start',
      live.on ? '停止共享' : '开始共享',
      live.on ? 'player-stop' : 'player-play',
      shortcut() + ' Enter',
    ],
    ['check', '检测网络 · ' + site.name, 'activity'],
    ['site', '选择检测网站', 'world'],
    ['addSite', '添加检测网站', 'plus'],
    ...state.sites.list.map((entry, i) => ['test:' + i, '检测 · ' + entry.name, 'world-check']),
    ['settings', '连接设置', 'settings'],
    ['sidebar', st.pinned ? '取消固定侧栏' : '固定展开侧栏', 'layout-sidebar', shortcut() + ' B'],
    ...Object.entries(nav).map(([k, [label, i]]) => ['nav:' + k, label, i]),
    ['new', '添加网络出口', 'plus'],
    ...state.profiles.map((p) => ['select:' + p.id, '切换到 ' + p.name, pIcon(p)]),
    ['mode:gateway', '网关模式', 'router'],
    ['mode:mixed', '混合代理', 'arrows-exchange'],
    ['copy:all', '复制接入参数', 'copy'],
    ['refresh', '刷新网络', 'refresh'],
    ['theme', st.theme === 'dark' ? '浅色外观' : '深色外观', 'moon'],
    ['help', '使用指南', 'help', 'F1'],
  ];
  modal(
    `<div id="palette" role="dialog" aria-modal="true" aria-label="搜索命令">
       <div class="row commandbox">${icon('search')}<input placeholder="搜索命令、页面或出口…" aria-label="搜索命令"><kbd>Esc</kbd></div>
       <div class="commandbody"></div><div class="commandfoot">命令菜单 ${blank}<kbd>↑</kbd><kbd>↓</kbd> 选择 <kbd>Enter</kbd> 执行</div></div>`,
    '#palette input',
  );
  $('#palette input').oninput = () => {
    let s = $('#palette input').value.trim().toLowerCase();
    actions = commands.filter(([cmd, name]) => (cmd + name).toLowerCase().includes(s));
    $('.commandbody').innerHTML =
      actions
        .map(([go, name, i, key]) =>
          button(
            'action:' + go,
            `<span class="fill ell">${esc(name)}</span>${key ? '<kbd>' + key + '</kbd>' : ''}`,
            i,
            'option',
          ),
        )
        .join('') || '<div class="poplabel">没有匹配的命令</div>';
    focusCommand(0);
  };
  $('#palette input').oninput();
}
function focusCommand(idx) {
  focusIndex = actions.length ? (idx + actions.length) % actions.length : 0;
  $$('.commandbody .option').forEach((el, i) => el.classList.toggle('focus', i === focusIndex));
  $('.commandbody .focus')?.scrollIntoView({ block: 'nearest' });
}
function showPage(k) {
  page = k;
  $('#scroll').scrollTop = 0;

  render();
}
function go(cmd, el) {
  if (!state) return;
  const [key, id] = cmd.split(':');
  hidePop();
  if (key === 'action') {
    closeOverlay();
    return go(cmd.slice(7), el);
  }
  if (key === 'nav') return showPage(id);
  if (key === 'close') return closeOverlay();
  if (key === 'sidebar') {
    const pin = !st.pinned;
    holdCompact = !pin && (insideRail || focusRail);
    return change('pin', pin);
  }
  if (key === 'commands') return commandPalette();
  if (key === 'help') return help();
  if (key === 'reveal') {
    const secret = $('#f-password'),
      show = secret.type === 'password';
    secret.type = show ? 'text' : 'password';
    el.innerHTML = icon(show ? 'eye-off' : 'eye');
    el.title = show ? '隐藏密码' : '显示密码';
    el.setAttribute('aria-label', el.title);
    return;
  }
  if (key === 'theme') return change('theme', st.theme === 'dark' ? 'light' : 'dark');
  if (key === 'refresh') return change('refresh', null, '已刷新网卡和系统代理');
  if (key === 'check') return runCheck();
  if (key === 'clear') {
    historyList = [];
    lastCheck = null;
    render();
    return;
  }
  if (key === 'dismiss') {
    lastCheck = null;
    $('#notices').innerHTML = notices();
    return;
  }
  if (key === 'site') return sitePicker();
  if (key === 'test') return chooseAndTest(state.sites.list[+id]);
  if (key === 'addSite' && !checking) return siteEditor();
  if (key === 'editSite') return siteEditor(state.sites.list[+id]);
  if (key === 'removeSite') return removeSiteDialog(+id);
  if (key === 'deleteSite') {
    return change('siteRemove', state.sites.list[+id].url, '已删除检测网站').then((ok) => {
      if (ok) sitePicker();
    });
  }
  if (key === 'stop') return change('stop', null, '已停止共享');
  if (key === 'start') {
    if (!canStart()) {
      toast('当前无法启动，请检查接入方式、网卡和网关状态', true);
      return;
    }
    return change('start', null, '共享已启动');
  }
  if (key === 'new' || key === 'edit') return profilePanel(id);
  if (key === 'clone') return profilePanel('', true);
  if (key === 'remove') {
    if (live.on) {
      toast('请先停止共享，再删除出口');
      return;
    }
    return removeProfile(id);
  }
  if (key === 'delete') return change('delete', id, '已删除出口');
  if (key === 'more')
    return menu(
      el,
      option('edit:' + id, '编辑并使用', 'pencil') +
        option('remove:' + id, '删除出口', 'trash', false, '', 'danger'),
    );
  if (key === 'profiles')
    return menu(
      el,
      state.profiles
        .map((p) => option('select:' + p.id, p.name, pIcon(p), st.active === p.id, endpoint(p)))
        .join('') +
        '<hr>' +
        option('new', '添加出口', 'plus'),
    );
  if (key === 'select') {
    if (id === st.active) {
      if (page !== 'home') showPage('home');
      return;
    }
    return change('select', id, '已切换出口');
  }
  if (key === 'networks')
    return menu(
      el,
      state.networks
        .map((n) =>
          option(
            'ip:' + n.ip,
            n.name + (n.virtual_card ? ' · 虚拟' : ''),
            n.wifi ? 'wifi' : 'router',
            n.ip === st.ip,
            n.ip,
          ),
        )
        .join('') +
        '<hr>' +
        option('refresh', '刷新网卡', 'refresh'),
    );
  if (key === 'ip' && id !== st.ip) return change('set', { ...st, ip: id }, '已选择网卡');
  if (key === 'udp') {
    let html = '<div class="poplabel">当前策略 · ' + udpInfo().label + '</div>';
    if (st.active === 'auto') html += option('clone', '另存为自定义出口', 'plus', false, '可修改 UDP 策略');
    else if (st.active !== 'direct')
      html += option('edit:' + st.active, '编辑 UDP 策略', 'adjustments-horizontal');
    return menu(el, html + option('help', '了解 UDP 支持', 'help'));
  }
  if (key === 'settings') return settings();
  if (key === 'mode' && id !== st.mode) return change('set', { ...st, mode: id });
  if (key === 'pad') return change('pad', !padded);
  if (key === 'device')
    return menu(
      el,
      (state.plan?.devices || [])
        .map((a, i) => option('show:' + i, '设备 ' + (i + 1), 'devices', device === i, a))
        .join(''),
    );
  if (key === 'show') {
    device = +id;
    if (page !== 'home') showPage('home');
    else $('#params').innerHTML = parameters();
    return;
  }
  if (key === 'copyip') return copyValue(id);
  if (key === 'copy')
    return copyValue(
      id === 'all'
        ? rows()
            .map(([k, v]) => k + '  ' + v)
            .join('\r\n')
        : rows()[+id][1],
    );
}
document.addEventListener('click', (e) => {
  const el = e.target.closest('button[data-go]');
  if (!el && !e.target.closest('#pop')) hidePop();
  if (e.target === $('#overlay')) closeOverlay();

  if (el && !el.disabled) go(el.dataset.go, el);
});
document.addEventListener('keydown', (e) => {
  if (!state || e.isComposing) return;
  const key = e.key.toLowerCase(),
    ctrl = e.ctrlKey || e.metaKey;
  const hasPop = $('#pop').childElementCount > 0,
    overlay = $('#overlay').childElementCount > 0;
  if (key === 'escape') {
    e.preventDefault();
    if (hasPop) hidePop(true);
    else if (overlay) closeOverlay();
    else {
      holdCompact = insideRail || focusRail;
      deferRail();
    }
    return;
  }
  if (hasPop) {
    const buttons = $$('#pop button');
    if (key === 'arrowdown' || key === 'arrowup') {
      e.preventDefault();
      const index = buttons.indexOf(document.activeElement);
      buttons[(index + (key === 'arrowup' ? -1 : 1) + buttons.length) % buttons.length]?.focus();
    } else if (key === 'tab') hidePop();
    return;
  }
  if ($('#palette')) {
    if (['arrowdown', 'arrowup', 'enter'].includes(key)) {
      e.preventDefault();
      if (key === 'enter') $('.commandbody .focus')?.click();
      else focusCommand(focusIndex + (key === 'arrowdown' ? 1 : -1));
    } else if (ctrl && key === 'k') {
      e.preventDefault();
      closeOverlay();
    } else if (key === 'tab') {
      e.preventDefault();
      $('#palette input').focus();
    }
    return;
  }
  if (overlay) {
    if (key === 'tab') {
      const els = $$(
        '#overlay button:not(:disabled),#overlay input:not(:disabled),#overlay select:not(:disabled)',
      ).filter((x) => x.getClientRects().length > 0);
      if (e.shiftKey && document.activeElement === els[0]) {
        e.preventDefault();
        els.at(-1)?.focus();
      } else if (!e.shiftKey && document.activeElement === els.at(-1)) {
        e.preventDefault();
        els[0]?.focus();
      }
    }
    return;
  }
  const cmd = ctrl
    ? { k: 'commands', b: 'sidebar', enter: live.on ? 'stop' : 'start' }[key]
    : key === 'f1'
      ? 'help'
      : '';
  if (cmd) {
    e.preventDefault();
    if (!e.repeat) go(cmd);
  }
});
window.addEventListener('resize', () => {
  hidePop();
});
$('#scroll').addEventListener('scroll', () => hidePop());
Promise.allSettled([
  document.fonts.load('450 14px "Link Inter"', 'LinkShare'),
  document.fonts.load('450 14px "Link SC"', '网络共享'),
])
  .then(() => change('boot'))
  .then(() => setInterval(tick, 1000));
