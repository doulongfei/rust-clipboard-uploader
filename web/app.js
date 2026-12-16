const definitions = [['home', '概览'], ['queue', '上传队列'], ['history', '上传历史'], ['cloud', '图床与接口'], ['bolt', '自动化'], ['settings', '通用设置']];
const colours = ['#6154df', '#177bd8', '#17896d', '#db704a', '#c55189'];
const clone = o => JSON.parse(JSON.stringify(o));
const host = (url = cfg.address) => {
  try {
    return new URL(url).host || '未配置';
  } catch {
    return '未配置';
  }
};
const active = t => ['上传中', '等待上传', '解析响应', '等待重试'].includes(t.state),
  failed = t => ['失败', '结果未知', '解析失败', '已暂停'].includes(t.state),
  pending = () => tasks.filter(t => active(t) || failed(t)),
  lookupRecord = id => [...items, ...recent, ...tasks].find(t => t.id === id),
  listening = () => state === '监听中';
const listenStatus = () => state;

function theme() {
  const appearance = pageId === 5 && dirty ? draft : cfg;
  let dark = appearance.theme === '深色' || appearance.theme === '跟随系统' && matchMedia('(prefers-color-scheme:dark)').matches;
  let v = document.documentElement;
  v.dataset.dark = dark ? '1' : '0';
  let a = colours[appearance.accent];
  for (let k of ['--a', '--a2', '--tint', '--primary-top', '--primary-bottom']) v.style.removeProperty(k);
  if (appearance.accent) {
    v.style.setProperty('--primary-top', 'color-mix(in srgb,' + a + ' 95%, white)');
    v.style.setProperty('--primary-bottom', 'color-mix(in srgb,' + a + ' 84%, #15102b)');
    v.style.setProperty('--a', dark ? 'color-mix(in srgb,' + a + ' 54%, white)' : a);
    v.style.setProperty('--a2', a);
    v.style.setProperty('--tint', 'color-mix(in srgb,' + a + ' ' + (dark ? '25' : '10') + '%, var(--paper))');
  }
}

function button(txt, act, ic = '', cl = 'btn', attr = '') {
  return '<button type="button" class="' + cl + '" data-act="' + act + '" ' + attr + '>' + (ic ? icon(ic) : '') + txt + '</button>';
}

function ib(ic, act, title, extra = '') {
  return button('', act, ic, 'icon ' + extra, 'aria-label="' + esc(title) + '" title="' + esc(title) + '"');
}
const badge = (txt, cl = '', dot = false) => '<span class="chip ' + cl + '">' + (dot ? '<i class="dot"></i>' : '') + esc(txt) + '</span>';
const notice = (txt, kind = '') => '<div class="banner ' + kind + '">' +
    icon(kind === 'warn' ? 'warn' : kind === 'ok' ? 'check' : 'info') + '<span>' + txt + '</span></div>';

// UI supplies opaque IDs only. The native handler enforces the same policy independently.
function expired(t) {
  if (!t?.expires) return !!t?.expired;
  const stamp=Number(t.expires) || Date.parse(t.expires);
  return t.expired || (stamp>0 && stamp<=Date.now());
}
function previewable(t) {
  if (expired(t)) return false;
  if (!t.url) return !!t.original;
  if (!cfg.network) return false;
  try {
    const url = new URL(t.preview || t.url);
    return url.protocol === 'https:' && url.origin === new URL(cfg.address).origin &&
      !url.username && !url.password && !url.search && !url.hash &&
      (cfg.provider !== 'imgBed' || url.pathname.startsWith('/file/'));
  } catch { return false; }
}

const visibleImages = typeof IntersectionObserver === 'undefined' ? null : new IntersectionObserver(entries => {
  for (const entry of entries) {
    const img = entry.target;
    if (entry.isIntersecting && img.isConnected && !img.hasAttribute('src')) {
      img.src = img.dataset.card;
      visibleImages.unobserve(img);
    }
  }
});

function observeCards(root) {
  if (visibleImages) {
    for (const img of root.querySelectorAll('img[data-card]:not([src])')) visibleImages.observe(img);
  }
}

function thumb(t, full = false) {
  if (previewable(t)) {
    const src = 'rcu-preview://' + (full ? 'full/' : 'card/') + encodeURIComponent(t.id) + (t.url ? '?remote' : '?task');
    return '<img draggable="false" alt="' + esc(t.name) + '" class="art" data-preview="' + esc(t.id) +
      '" ' + (full ? 'data-act="zoom" src' : visibleImages ? 'data-card' : 'loading="lazy" src') + '="' + src + '">';
  }
  return fallback(t, full);
}

function fallback(t, full) {
  if (expired(t)) return '<span class="placeholder">链接已过期</span>';
  if (t?.thumb && !full) return '<img class="art" alt="旧版缩略图" src="data:image/png;base64,' + esc(t.thumb) + '">';
  const info = !t?.url ? '任务原图已释放' : !cfg.network ? '已关闭网络预览' :
    !previewable(t) ? '此链接不支持自动预览，请在浏览器打开' : '图片暂不可用，请检查网络或链接';
  return '<span class="placeholder" title="' + info + '">' + icon('image') + (full ? info : '') + '</span>';
}

document.addEventListener('error', e => {
  const img = e.target;
  if (img.dataset?.preview && img.isConnected) {
    const full = !!img.closest('.largepic');
    if (full) $('#zoomMode')?.remove();
    img.outerHTML = fallback(lookupRecord(img.dataset.preview), full);
  }
}, true);

// Retain visible elements across queue updates without building an image cache.
function renderPage(root, html) {
  const existing = new Map();
  for (const img of document.querySelectorAll('#content img[data-preview]')) {
    if (root.contains(img)) {
      visibleImages?.unobserve(img);
      existing.set(img.dataset.card || img.src, img);
    }
  }
  if (!existing.size) {
    root.innerHTML = html;
    observeCards(root);
    return;
  }
  const template = document.createElement('template');
  template.innerHTML = html;
  for (const img of template.content.querySelectorAll('img[data-preview]')) {
    const current = existing.get(img.dataset.card || img.src);
    if (current) img.replaceWith(current);
  }
  root.replaceChildren(template.content);
  observeCards(root);
}

function toast(txt) {
  clearTimeout(timer);
  let t = $('#toast');
  t.innerHTML = '<span>' + esc(txt) + '</span>';
  if ($('#dialog').open) $('#dialog').append(t);else document.body.append(t);
  timer = setTimeout(() => {
    t.innerHTML = '';
    document.body.append(t);
  }, 3800);
}

function seg(list, val, act, cl = '') {
  return '<div class="segment ' + cl + '">' + list.map((s, i) => button(typeof s === 'object' ? s[0] : s, act + ':' +
      i, typeof s === 'object' ? s[1] : '', i === val ? 'sel' : '', (act === 'layout' ? 'aria-label="' + (i ? '列表视图' : '网格视图') +
      '" title="' + (i ? '列表视图' : '网格视图') + '" ' : '') + 'aria-pressed="' + (i === val) + '"')).join('') + '</div>';
}

function part(title, html, extra = '', num = '') {
  return '<section class="section"><div class="spread"><div class="row"><h2>' + title + '</h2>' + (!num ? '' : '<span class="tagnum">' +
      num + '</span>') + '</div>' + extra + '</div>' + html + '</section>';
}

function gotoBtn(label, to) {
  return button(label + icon('right'), 'nav:' + to, '', 'link i14');
}

function nav() {
  const link = i => button(definitions[i][1] + (i === 1 && pending().length ? '<span class="tagnum">' + pending().length +
      '</span>' : ''), 'nav:' + i, definitions[i][0], 'nav' + (i === pageId ? ' on' : ''), pageId === i ? 'aria-current="page"' : '');
  $('#sidebar').innerHTML = '<div class="lights" aria-hidden="false">' + ib('panel', 'sidebar', '收起侧边栏') + '</div><div class="brand">' +
      logo + '<strong>Clipboard</strong></div><div class="label">工作区</div>' + [0, 1, 2].map(link).join('') +
      '<div class="label" style="margin-top:27px">偏好设置</div>' + [3, 4, 5].map(link).join('') + '<div class="sfoot">' +
      button('<span class="cloud">' + icon('cloud') + '<i class="dot" style="background:' + (valid && !stopped ? '#21b484' : '#a5a9b7') +
      '"></i></span><span class="grow"><b>' + cfg.provider + '</b><span class="tiny cut">' + esc(host()) + '</span></span>' +
      icon('right'), 'nav:3', '', 'server') + '<div class="sidetool">' + button('快捷操作', 'tray', 'tray', 'traybtn i16') +
      ib(document.documentElement.dataset.dark === '1' ? 'sun' : 'moon', 'theme', '切换浅色与深色外观', 'i16') + '</div></div>';
  $('#bar').innerHTML = ib('panel', 'sidebar', '展开侧边栏', 'burger') + '<h1>' + definitions[pageId][1] + '</h1><div class="spacer"></div>' +
      (pageId < 3 ? ib('plus', 'choose', '添加本地图片') + button('上传剪贴板' + (cfg.shortcut ? '<span class="key">' + esc(cfg.shortcut) +
      '</span>' : ''), 'upload', 'upload', 'btn primary', stopped || !valid ? 'disabled' : '') : pageId === 3 ? button('高级配置', 'yaml', 'code', 'btn sm') : pageId === 4 ? button('恢复默认', 'defaults', 'retry', 'btn sm') : button('关于 Clipboard', 'about', 'info', 'btn sm'));
}

function hero() {
  let on = listening(),
    msg = stopped ? '后台服务已停止，自动上传暂不可用' : !valid ? '保存图床地址后可手动上传，也可按需开启监听' : !cfg.watch ? '当前仅在你手动选择时上传图片' : paused ? '已暂停自动上传，期间可手动上传' : '截图和复制的图片将自动上传到 ' +
        esc(host());
  let action = on ? 'pauseMenu' : stopped ? 'restart' : !valid ? 'nav:3' : !cfg.watch ? 'enable' : 'resume',
    txt = on ? '暂停监听' : stopped ? '重启后台服务' : !valid ? '配置图床' : !cfg.watch ? '开启监听' : '恢复监听';
  return '<div class="hero ' + (on ? '' : 'sleep') + '"><img class="scene" src="' + banner + '" alt=""><div class="row"><h2>剪贴板监听</h2>' +
      badge(listenStatus(), on ? 'good' : paused ? 'warn' : 'idle', true) + '</div><p>' + msg + '</p><div class="row">' + button(txt +
      (on ? icon('down') : ''), action, on ? 'pause' : stopped ? 'retry' : !valid ? 'cloud' : 'play') + button('自动化设置' +
      icon('right'), 'nav:4', '', 'link i14') + '</div></div>';
}

function tile(t) {
  const artwork = expired(t) || previewable(t) || t.thumb ? thumb(t) :
    '<span class="file-cover">'+icon('image')+'<span class="cut">'+esc(host(t.url))+'</span><small>'+esc(t.res)+'</small></span>';
  return '<article class="tile">' + button(artwork, 'view:' + t.id, '', 'picture', 'aria-label="预览 ' + esc(t.name) + '"') +
      ib('more', 'fileMenu:' + t.id, '更多操作', 'above') + '<div class="below"><div class="grow"><div class="name" title="' + esc(t.name) +
      '">' + esc(t.name) + '</div><div class="small cut">' + esc(t.time) + '　·　' + esc(expired(t)?'链接已过期':t.source) + '</div></div>' + ib('copy', 'copy:' +
      t.id, '复制链接', 'copy i16') + '</div></article>';
}
const noRows = (title, sub, act = '', sm = false) => '<div class="empty ' + (sm ? 'compact' : '') + '"><div class="cloud">' +
    icon('image') + '</div><h3>' + title + '</h3><div class="small">' + sub + '</div>' + act + '</div>';

function taskRow(t) {
  let running = active(t),
    done = t.state === '已完成',
    unparsed = t.state === '解析失败',
    unk = t.state === '结果未知',
    wait = t.state === '已暂停',
    end = t.state === '已过期';
  let detail = running ? '<div class="spread prog"><span>' + esc(t.state) + '</span>' + (t.until ? '<span data-until="' + t.until +
      '"></span>' : '') +
      '</div><div class="progress"><i class="working"></i></div>' : badge(t.state, done ? 'good' : unk || wait || unparsed ? 'warn' : end ? '' : 'err', true) +
      (t.reason ? '<span title="' + esc(t.reason) + '" class="reason" style="display:block">' + esc(t.reason) + '</span>' : '');
  let actions = done ? ib('copy', 'copy:' +
      t.id, '复制链接', 'copy i16') : running || end ? '' : unparsed ? button('重新解析', 'reparse:' + t.id, '', 'btn sm') : button(unk ? '核对' : wait ? '继续' : '重试', (unk ? 'confirmRetry:' : 'retry:') +
      t.id, unk ? '' : wait ? 'play' : 'retry', 'btn sm');
  return '<div class="item"><button class="thumb" data-act="view:' + t.id + '">' + thumb(t) +
      '</button><div class="grow"><div class="name">' + esc(t.name) + '</div><div class="small cut">' + esc(t.label) +
      '</div></div><div class="detail">' + detail + '</div><div class="right">' + actions + ib('more', 'taskMenu:' + t.id, '任务操作') +
      '</div></div>';
}

function home() {
  let p = pending();
  return '<div class="home">' + hero() + part('最近上传', recent.length ? '<div class="grid">' + recent.slice(0, 3).map(tile).join('') +
      '</div>' : noRows(cfg.history?'暂无上传记录':'本地历史已关闭', cfg.history?'完成上传后，你可以在这里快速复制链接。':'你仍可从上传队列中复制本次运行的链接。', '', true), gotoBtn('查看全部', 2)) + part('上传队列', p.length ? '<div class="list">' +
      p.slice(0, 2).map(taskRow).join('') + '</div>' : noRows('队列为空', '当前没有需要处理的任务。', '', true), gotoBtn('查看队列', 1), p.length) +
      '</div>';
}

function queue() {
  let groups = [['全部', tasks], ['进行中', tasks.filter(active)], ['待处理', tasks.filter(failed)], ['已完成', tasks.filter(t => t.state === '已完成')]],
    rows = groups.find(g => g[0] === filter)[1];
  return '<div class="toolrow">' + seg(groups.map(g => g[0] + ' <span class="cnt">' + g[1].length +
      '</span>'), groups.findIndex(g => g[0] === filter), 'filter') +
      button('清除完成和过期', 'clearDone', 'trash', 'btn sm', tasks.some(t => ['已过期', '已完成'].includes(t.state)) ? '' : 'disabled') + '</div>' +
      (rows.length ? '<div class="list">' + rows.map(taskRow).join('') +
      '</div>' : noRows('这里没有任务', '可以直接拖入图片，或切换筛选条件。', button('选择图片', 'choose', 'plus', 'btn'))) +
      notice('这里展示本次运行的任务。结果未知时，请先在图床核对文件，避免重复上传。');
}

function historyResults() {
  let results = items,
    days = [...new Set(results.map(t => t.day))];
  let html = results.length ? days.map(day => {
    let arr = results.filter(t => t.day === day);
    return part(esc(day), layout === 'grid' ? '<div class="grid">' + arr.map(tile).join('') + '</div>' : '<div class="list">' +
        arr.map(t => '<div class="item"><button class="thumb" data-act="view:' + t.id + '">' + thumb(t) +
        '</button><div class="grow"><div class="name">' + esc(t.name) + '</div><div class="small cut">' + esc(t.url) +
        '</div></div><div class="detail small">' + esc(t.time) + ' · ' + esc(expired(t)?'链接已过期':t.source) + '</div><div class="right">' +
        ib('copy', 'copy:' + t.id, '复制链接') + ib('more', 'fileMenu:' + t.id, '更多操作') + '</div></div>').join('') +
        '</div>', '', arr.length);
  }).join('') : noRows(query ? '未找到匹配的图片' : '还没有上传历史', query ? '换一个文件名、日期或链接试试。' : '上传后的图片将按日期排列。', button(query ? '清空搜索' : '选择图片', query ? 'resetSearch' : 'choose', query ? 'cross' : 'plus'));
  if (items.length && !cfg.network && layout==='grid') {
    html += notice('网络预览已关闭。可在「通用设置」开启，图片不会写入本地历史库。');
  }
  return html + '<div class="pager">' + button('上一页', 'previous', '', 'btn sm', page ? '' : 'disabled') + '<span class="small">第 ' +
      (page + 1) + ' 页</span>' + button('下一页', 'next', '', 'btn sm', items.length >= cfg.pageSize ? '' : 'disabled') + '</div>';
}

function historyPage() {
  return '<div class="history"><div class="toolrow"><label class="search">' + icon('search') +
      '<input id="search" type="search" value="' + esc(query) +
      '" placeholder="搜索文件名、日期或链接" autocomplete="off"></label><div class="row">' +
      seg([['', 'home'], ['', 'queue']], layout === 'grid' ? 0 : 1, 'layout') + ib('more', 'historyMenu', '历史操作') +
      '</div></div><div id="results">' + historyResults() + '</div></div>';
}

function draw(keep = false) {
  let sc = $('#scroll'),
    y = keep ? sc.scrollTop : 0;
  closePop();
  theme();
  nav();
  renderPage($('#content'), [home, queue, historyPage, providers, automation, general][pageId]());
  footer();
  updateWait();
  sc.scrollTop = y;
  $('#bar').classList.toggle('scrolled', y > 2);
}

function modal(title, body, foot = '', big = false) {
  closePop();
  let d = $('#dialog');
  if (d.contains($('#toast'))) document.body.append($('#toast'));
  if (d.open) d.close();
  d.className = big ? 'big' : '';
  d.innerHTML = '<div class="spread modalhead"><h2 class="cut">' + esc(title) + '</h2>' + ib('cross', 'close', '关闭') +
      '</div><div class="modalbody">' + body + '</div>' + (foot ? '<div class="modalfoot">' + foot + '</div>' : '');
  d.showModal();
  d.scrollTop = 0;
}
const cancel = () => button('取消', 'close', '', 'btn');

function closeModal() {
  let d = $('#dialog');
  if (d.open) d.close();
}

function confirmBox(title, body, ok, act, red = false) {
  modal(title, '<p>' + body + '</p>', cancel() + button(ok, act, '', red ? 'btn destruct' : 'btn primary'));
}

function closePop() {
  if (visibleImages) for (const img of $$('#popup img[data-card]')) visibleImages.unobserve(img);
  $('#popup')?.remove();
}

function pop(el, html, cls = '') {
  closePop();
  let q = document.createElement('div');
  q.id = 'popup';
  q.className = 'pop ' + cls;
  q.innerHTML = html;
  document.body.append(q);
  observeCards(q);
  let b = el.getBoundingClientRect(),
    w = q.offsetWidth,
    h = q.offsetHeight;
  let x = cls === 'tray' ? b.left : b.right - w,
    y = b.bottom + 7;
  if (y + h > innerHeight - 10) y = b.top - h - 7;
  q.style.left = Math.max(10, Math.min(innerWidth - w - 10, x)) + 'px';
  q.style.top = Math.max(10, Math.min(innerHeight - h - 10, y)) + 'px';
}
const choice = (label, a, ic, k = '') => button(label, a, ic, 'choice ' + k),
  sep = '<div class="hair"></div>';

function tray(el) {
  let rec = recent.slice(0, 3).map(t => '<div class="minirow"><button class="miniThumb" data-act="view:' + t.id + '">' + thumb(t) +
      '</button><div class="grow"><div class="name">' + esc(t.name) + '</div></div>' + ib('copy', 'copy:' + t.id, '复制链接', 'i16') +
      '</div>').join('');
  pop(el, '<div class="trayhead row">' + logo + '<div class="grow"><b>Clipboard</b><div class="tiny cut">' + esc(host()) +
      '</div></div>' + badge(listenStatus(), listening() ? 'good' : 'warn', true) + '</div>' +
      button('上传剪贴板', 'upload', 'upload', 'btn primary', !valid||stopped?'disabled':'') + (listening() ? choice('暂停监听' +
      icon('right'), 'subPause', 'pause') : stopped ? choice('重启服务', 'restart', 'retry') : choice(!valid?'配置图床':paused&&cfg.watch?'恢复监听':'开启监听', paused&&cfg.watch ? 'resume' : 'enable', 'play')) +
      sep + '<div class="eyebrow">最近上传</div>' + (rec || '<div class="small" style="padding:6px">暂无记录</div>') +
      choice('查看上传历史', 'nav:2', 'history') + sep + choice('显示主窗口', 'nav:0', 'panel') + choice('通用设置', 'nav:5', 'settings') +
      choice('退出 Clipboard', 'quit', 'cross'), 'tray');
}

function pauseMenu(el) {
  pop(el, '<div class="eyebrow">暂停监听</div>' + [5, 15, 60, -1].map((n, i) => choice(['5 分钟', '15 分钟', '1 小时', '直到手动恢复'][i], 'pause:' +
      n, 'pause')).join('') + sep + choice('关闭自动监听', 'disable', 'bolt'));
}

function parseDialog() {
  let example = draft.provider === 'imgBed' ? {
    src: '/file/alpine.png',
    url: 'https://img.example.com/file/alpine.png',
    publicUrl: 'https://cdn.example.com/alpine.png',
    expiresAt: 1800000000123
  } : {
    code: 0,
    data: {
      url: 'https://img.example.com/file/alpine.png'
    }
  };
  modal('离线解析响应', '<div class="col"><p class="small">根据当前草稿解析返回样例。使用与上传相同的 Rust 解析器，不发送请求。</p><label class="field">响应内容<textarea rows="10" class="code" id="jsontext">' +
      esc(draft.provider !== 'imgBed' && draft.response === '简单路径' && draft.simple === 'text' ? example.data.url : JSON.stringify(example, null, 2)) +
      '</textarea></label></div><div class="output" id="parsed">点击解析，查看提取的链接。</div>', button('关闭', 'close', '', 'btn') +
      button('解析响应', 'parseNow', 'play', 'btn primary'), true);
}
let saved,
  baseConfig,
  cfg,
  draft,
  version,
  login = -1,
  valid = false,
  paused = false,
  stopped = false,
  state = '正在启动';
let pageId = 0,
  filter = '全部',
  layout = 'grid',
  copymode = 'URL',
  timer,
  authOpen = false,
  dirty = false,
  credentialDraft = false;
let items = [],
  recent = [],
  tasks = [],
  page = 0,
  query = '',
  searchTimer,
  clock;
const send = (action, fields = {}) => window.webkit.messageHandlers.clipboard.postMessage({
  action,
  ...fields
});

function asItem(r) {
  const [day, time] = r.date.split(' ');
  let name = r.src || r.url;
  try {
    name = decodeURIComponent(new URL(r.url).pathname.split('/').pop()) || name;
  } catch {}
  const [w, h] = r.dimensions;
  return {
    ...r,
    day,
    time: time || '',
    name,
    res: w && h ? w + ' × ' + h : '—',
    source: r.source || '历史记录'
  };
}

function asTask(r) {
  const [stamp, res, size] = r.label.split('  ·  ');
  const [time, source] = stamp.split('   ');
  let name = (source || '图片') + ' · ' + time;
  if (r.url) {
    try {
      name = decodeURIComponent(new URL(r.url).pathname.split('/').pop()) || name;
    } catch {}
  }
  return {
    ...r,
    time,
    source,
    res,
    size,
    name,
    until: r.wait ? Date.now() + r.wait : 0
  };
}

function updateWait() {
  clearTimeout(clock);
  const counters = $$('[data-until]');
  for (const el of counters) el.textContent = Math.max(0, Math.ceil((Number(el.dataset.until) - Date.now()) / 1000)) + ' 秒';
  if (counters.length) clock = setTimeout(updateWait, 1000);
}

function go(n, signal = true) {
  pageId = Number(n);
  if (signal) send('nav', {
    page: pageId
  });
  $('#app').classList.remove('open');
  if (pageId === 1) filter = '全部';
  draw();
}

function list(n = 0) {
  clearTimeout(searchTimer);
  send('list', {
    page: n,
    query
  });
}

function clearDraft() {
  providerDrafts = {};
  pendingImport = null;
  namingOpen = false;
  credentialDraft = false;
  dirty = false;
  baseConfig = clone(saved);
  draft = clone(cfg);
  authOpen = false;
}

function receivePacket(p) {
  let redraw = false;
  if ('state' in p) {
    state = p.state;
    stopped = state === '服务异常';
    paused = p.paused;
    redraw = pageId === 0;
  }
  if ('login' in p) {
    login = p.login;
    if (cfg) cfg.launch = draft.launch = [1, 2].includes(login);
    redraw = redraw || pageId === 5;
  }
  if (p.inspection) inspectRequest(p.inspection);
  if ('catalog' in p) {
    catalog=p.catalog;
    redraw=redraw || (pageId===3 && draft?.provider==='imgBed');
  }
  if (p.config) {
    saved = p.config;
    valid = p.valid;
    version = p.version;
    cfg = form(saved);
    if (p.reset || !dirty) clearDraft();
    else {
      draft.watch = cfg.watch;
      baseConfig.auto_watch = cfg.watch;
    }
    redraw = true;
  }
  if (p.saved || (p.error && $('#dialog [data-act="saveConfirmed"]'))) closeModal();
  if (p.tasks) {
    tasks = p.tasks.map(asTask);
    if (pageId < 2) redraw = true;
    else if (cfg) nav();
  }
  if (p.history) {
    recent = p.recent.map(asItem);
    if (query === p.query || p.reset) {
      page = p.page;
      query = p.query;
      items = p.history.map(asItem);
      if (pageId === 2 && $('#results')) renderPage($('#results'), historyResults());
    }
    if (pageId === 0) redraw = true;
  }
  if (p.directory || p.credential) {
    if (p.directory) draft.dir = p.directory;
    if (p.credential) draft.key = credentialDraft = true;
    changed();
    redraw = true;
  }
  if (p.yaml) modal('高级配置 · YAML', notice('可能包含明文请求头和参数，请勿分享。钥匙串令牌不会显示。') +
      '<textarea class="code" id="yaml" rows="17" spellcheck="false">' + esc(p.yaml) + '</textarea>', cancel() +
      button('应用到草稿', 'import', '', 'btn primary'), true);
  if (p.draft) {
    closeModal();
    if (p.draft.upload_url !== draft.address || p.draft.provider !== baseConfig.provider) {
      send('unlink');
      credentialDraft = false;
    }
    providerDrafts={};
    baseConfig = p.draft;
    draft = form(baseConfig);
    if (credentialDraft) draft.key = true;
    changed();
    redraw = true;
  }
  if ('parsed' in p || p.parseError) {
    const out = $('#parsed');
    if (out) {
      out.textContent = p.parseError || '已提取链接　' + p.parsed;
      out.className = 'output ' + (p.parseError ? 'warn' : 'ok');
    }
  }
  if ('navigate' in p) {
    closeModal();
    go(p.navigate, false);
  } else if (redraw && cfg) {
    const active=document.activeElement;
    const bind=active?.dataset?.bind, pair=active?.dataset?.pair;
    const cursor=active?.selectionStart;
    draw(true);
    if (p.catalog && (bind || pair)) {
      const field=$(bind?'[data-bind="'+bind+'"]':'[data-pair="'+pair+'"]');
      field?.focus();
      if (cursor!=null) field?.setSelectionRange(cursor,cursor);
    }
  }
  if (p.notice || p.error) toast(p.error || p.notice);
  if (p.smoke) smokeTest();
  if (checkingParser && (p.parsed || p.parseError || p.error)) {
    checkingParser=false;
    const probe = (kind, w, h) => new Promise(resolve => {
      const image = new Image();
      image.onload = () => resolve(image.naturalWidth === w && image.naturalHeight === h);
      image.onerror = () => resolve(false);
      image.src = 'rcu-preview://' + kind + '/fixture';
    });
    Promise.all([probe('card', 768, 512), probe('full', 1152, 768)]).then(([card, full]) => {
      send('smoke', {ok:p.parsed==='https://img.example.com/file/alpine.png' && card && full,
        detail:'Parser and native preview, card=' + card + ', full=' + full});
    });
  }
}
window.receive = receivePacket;
window.dragFiles = on => $('#drop').classList.toggle('show', on);

function fmt(url, mode) {
  if (mode === 'Markdown') return '![](<' + url.replace(/>/g, '%3E').replace(/</g, '%3C') + '>)';
  if (mode === 'HTML') return '<img src="' +
      url.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;') + '" alt="">';
  if (mode === 'BBCode') return '[img]' + url.replace(/\[/g, '%5B').replace(/\]/g, '%5D') + '[/img]';
  return url;
}

function preview(t) {
  if (!t) return;
  const id = t.id;
  const details = [['来源', t.source], ['尺寸', t.res], t.size ? ['大小', t.size] : ['日期', t.day], ['时间', t.time]].map(([k, v]) => '<div><div class="tiny">' +
      k + '</div><b>' + esc(v || '—') + '</b></div>').join('');
  const image = thumb(t, true);
  let output = '';
  if (t.url) output = seg(options.format, options.format.indexOf(copymode), 'format:' + id) +
      '<div class="url"><input readonly class="input" id="formatted" value="' + esc(fmt(t.url, copymode)) + '">' +
      button('复制', 'copyfmt:' + id, 'copy', 'btn primary') + '</div>';else output = notice(esc(t.state + '　' +
      (t.reason || '上传完成后即可复制链接。')), failed(t) ? 'warn' : '');
  if (t.expires) {
    const time = new Date(Number(t.expires) || t.expires);
    if (Number.isFinite(time.getTime())) output = notice((expired(t)?'链接已过期 · ':'有效期至 ')+esc(time.toLocaleString())) + output;
  }
  modal(t.name, '<div class="largepic">' + image + '</div><div class="details">' + details + '</div>' +
      output, (!t.state ? button('从历史移除', 'delete:' + id, 'trash', 'btn red sm') + '<span class="spacer"></span>' : '') +
      (previewable(t) ? button('原始尺寸', 'zoom', '', 'btn sm', 'id="zoomMode"') : '') +
      (t.url ? button('在浏览器打开', 'open:' + id, 'link', 'btn') : '') +
      button('完成', 'close', '', 'btn'), true);
  $('#dialog').classList.add('viewer');
}

function handle(act, el) {
  const [action, id, j] = act.split(':'),
    t = lookupRecord(id);
  if (action !== 'subPause') closePop();
  switch (action) {
    case 'nav':
      go(id);
      break;
    case 'sidebar':
      $('#app').classList.toggle(innerWidth <= 860 ? 'open' : 'collapsed');
      break;
    case 'theme':
      {
        const next = document.documentElement.dataset.dark === '1' ? '浅色' : '深色';
        if (dirty || !valid) {
          draft.theme = next;
          changed();
          go(5);
          toast('请确认并保存主题设置');
          break;
        }
        send('save', {
          config: {
            ...saved,
            theme_mode: next === '浅色' ? 'light' : 'dark'
          }
        });
        break;
      }
    case 'tray':
      tray(el);
      break;
    case 'subPause':
      pauseMenu($('[data-act="tray"]'));
      break;
    case 'pauseMenu':
      pauseMenu(el);
      break;
    case 'pause':
      send('pause', {
        minutes: +id
      });
      break;
    case 'disable':
    case 'enable':
      if (!valid) go(3);
      else send('watch', {
        on: action === 'enable'
      });
      break;
    case 'test':
      confirmBox('上传测试图片？', '会向 ' + esc(host()) + ' 发送 16 × 16 测试图，并在图床创建文件。', '上传测试图', 'testNow');
      break;
    case 'testNow':
      closeModal();
      send('test');
      break;
    case 'system':
    case 'choose':
    case 'upload':
    case 'resume':
    case 'restart':
    case 'quit':
    case 'folder':
      send(action);
      break;
    case 'zoom': {
      const image = $('.largepic img');
      if (image?.naturalWidth) {
        const zoomed = image.parentElement.classList.toggle('zoomed');
        $('#zoomMode').textContent = zoomed ? '适应窗口' : '原始尺寸';
      }
      break;
    }
    case 'view':
      copymode = cfg.format;
      preview(t);
      break;
    case 'format':
      copymode = options.format[+j];
      if (t?.url) {
        $('#formatted').value = fmt(t.url, copymode);
        for (const button of $$('#dialog .segment button')) {
          const selected = button.dataset.act === act;
          button.classList.toggle('sel', selected);
          button.setAttribute('aria-pressed', String(selected));
        }
      }
      break;
    case 'copy':
    case 'copyfmt':
    case 'md':
      if (t?.url) send('copy', {
        url: t.url,
        format: action === 'copyfmt' ? copymode.toLowerCase() : action === 'md' ? 'markdown' : 'url'
      });
      break;
    case 'close':
      closeModal();
      break;
    case 'open':
      if (t?.url) send('open', {url:t.url});
      break;
    case 'fileMenu':
      pop(el, choice('预览图片', 'view:' + id, 'image') + choice('复制链接', 'copy:' + id, 'link') + choice('复制 Markdown', 'md:' + id, 'code') +
          sep + choice('从历史移除', 'delete:' + id, 'trash', 'red'));
      break;
    case 'historyMenu':
      pop(el, choice('清空本地历史', 'clearHistory', 'trash', 'red'));
      break;
    case 'taskMenu':
      if (t) pop(el, choice('查看任务', 'view:' + id, 'image') + (t.url ? choice('复制链接', 'copy:' + id, 'copy') : '') +
          (['上传中', '解析响应'].includes(t.state) ? '' : sep + choice('移除任务', 'drop:' + id, 'trash', 'red')));
      break;
    case 'delete':
      if (t) confirmBox('从历史记录移除？', esc(t.name) + ' 将从本地历史移除，不影响图床上的文件。', '移除', 'deleteNow:' + id, true);
      break;
    case 'deleteNow':
      closeModal();
      send('delete', {
        id
      });
      break;
    case 'clearHistory':
      confirmBox('清空本地历史？', '将清除全部页面的本地历史及缩略图，图床文件不受影响。', '清空历史', 'purge', true);
      break;
    case 'purge':
      closeModal();
      send('purge');
      break;
    case 'clearDone':
      send('clear');
      break;
    case 'drop':
      if (t && !t.url) confirmBox('移除任务？', '将移除本地缓存，无法继续上传。', '移除', 'remove:' + id, true);else send('remove', {
        id
      });
      break;
    case 'remove':
      closeModal();
      send('remove', {
        id
      });
      break;
    case 'confirmRetry':
      if (t) confirmBox('确认重新发送？', esc(t.name) + ' 可能已被图床接收。请先核对，避免重复上传。', '确认重新发送', 'retry:' + id);
      break;
    case 'reparse':
      send('reparse', {id});
      break;
    case 'retry':
      closeModal();
      filter = '全部';
      send('retry', {
        id
      });
      break;
    case 'filter':
      filter = ['全部', '进行中', '待处理', '已完成'][id];
      draw();
      break;
    case 'resetSearch':
      query = '';
      draw();
      list();
      break;
    case 'next':
      list(page + 1);
      break;
    case 'previous':
      list(Math.max(0, page - 1));
      break;
    case 'layout':
      layout = +id ? 'list' : 'grid';
      draw(true);
      break;
    case 'extractBed':
      extractBed();
      break;
    case 'provider':
      switchProvider(id);
      break;
    case 'applyBedImport':
      commitImport();
      break;
    case 'discover':
      if (synced()) { send('discover'); toast('正在读取图床设置…'); }
      else toast('请先保存连接');
      break;
    case 'inspect':
      send('inspect',{config:configuration(),replace:credentialDraft});
      break;
    case 'naming':
      namingOpen=!namingOpen;
      draw(true);
      break;
    case 'toggle':
      if (id === 'launch') {
        send('login', {
          on: !draft.launch
        });
        break;
      }
      draft[id] = !draft[id];
      if(id==='followInstance') draft.channelName='';
      changed();
      draw(true);
      break;
    case 'set':
      draft[id] = options[id][j];
      if (id === 'authType') {
        if (draft.authType === 'authCode') Object.assign(draft, {header:'authCode', prefix:''});
        if (draft.authType === 'Bearer') Object.assign(draft, {header:'Authorization', prefix:'Bearer '});
        authOpen = draft.authType === '自定义';
      }
      changed();
      draw(true);
      break;
    case 'accent':
      draft.accent = +id;
      changed();
      draw(true);
      break;
    case 'discard':
      clearDraft();
      send('unlink');
      draw(true);
      toast('已撤销未保存的修改');
      break;
    case 'defaults':
      Object.assign(draft, {
        watch: false,
        watchFolder: false,
        dir: '',
        write: false,
        retry: true,
        notify: false,
        encode: 'PNG',
        policy: '保留新内容',
        format: 'URL',
        concurrency: 2,
        maxSize: 32
      });
      changed();
      draw(true);
      break;
    case 'save':
    case 'saveConfirmed':
      save(action === 'saveConfirmed');
      break;
    case 'auth':
      authOpen = !authOpen;
      draw(true);
      break;
    case 'add':
      draft[id].push(['', '']);
      changed();
      draw(true);
      break;
    case 'removePair':
      draft[id].splice(+j, 1);
      changed();
      draw(true);
      break;
    case 'parse':
      parseDialog();
      break;
    case 'parseNow':
      send('parse', {
        config: configuration(),
        sample: $('#jsontext').value
      });
      break;
    case 'yaml':
      send('yaml', {
        config: configuration()
      });
      break;
    case 'import':
      send('import', {
        yaml: $('#yaml').value
      });
      break;
    case 'key':
      send('key', {
        address: draft.provider==='imgBed'?endpoint(draft.address):draft.address
      });
      break;
    case 'unlink':
      draft.key = false;
      credentialDraft = false;
      send('unlink');
      changed();
      draw(true);
      break;
    case 'about':
      modal('关于 Clipboard', '<div class="row">' + logo + '<div><h2>Clipboard</h2><span class="small">macOS 剪贴板上传助手 · v' + esc(version) +
          '</span></div></div>', button('完成', 'close', '', 'btn primary'));
      break;
  }
}
document.addEventListener('click', e => {
  const el = e.target.closest('[data-act]');
  if (el) {
    try {
      handle(el.dataset.act, el);
    } catch (error) {
      toast(error.message);
    }
    return;
  }
  if (!e.target.closest('#popup')) closePop();
  if (e.target === $('#dialog')) {
    const b = e.target.getBoundingClientRect();
    if (e.clientX < b.left || e.clientY < b.top || e.clientY > b.bottom || e.clientX > b.right) closeModal();
  }
});
document.addEventListener('input', e => {
  const el = e.target,
    k = el.dataset.bind;
  if (el.id === 'search') {
    query = el.value.trim();
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => list(), 220);
    return;
  }
  if (el.dataset.pair) {
    let [key, i, j] = el.dataset.pair.split(':');
    draft[key][i][j] = el.value;
    changed();
  }
  if (k) {
    draft[k] = ['range', 'number'].includes(el.type) ? Number(el.value) : el.value;
    if (k === 'concurrency') $('#count').textContent = el.value;
    if (k==='channel') {
      draft.channelName='';
      draft.followInstance=draft.channel==='web';
      draft.compress=false;
    }
    if (k==='folderMode' && draft.folderMode!=='fixed') draft.folder='';
    if (k==='folder' || k==='channelName') $('#destination').textContent=destination();
    if (k === 'address') {
      draft.gatewayConfirmed=false;
      if (draft.provider==='imgBed') {
        const masked=displayAddress(draft.address);
        if (masked!==draft.address) el.value=masked;
        const refresh=$('[data-act="discover"]');
        if (refresh) refresh.disabled=!synced();
        try { $('#endpoint').textContent=endpoint(draft.address).split('?')[0]; }
        catch { $('#endpoint').textContent='请检查图床地址'; }
      }
      $('#targetNotice').innerHTML = targetNotice();
      if (credentialDraft) {
        send('unlink');
        credentialDraft = false;
        draft.key = false;
        const pos=el.selectionStart;
        draw(true);
        const field=$('[data-bind="address"]');
        field.focus();
        if(pos!==null) field.setSelectionRange(pos,pos);
      }
    }
    changed();
    if (el.tagName==='SELECT') draw(true);
  }
});
$('#scroll').addEventListener('scroll', () => {
  $('#bar').classList.toggle('scrolled', $('#scroll').scrollTop > 2);
  closePop();
}, {
  passive: true
});
$('#dialog').addEventListener('close', () => {
  const dialog = $('#dialog');
  if (!dialog.open) {
    pendingImport=null;
    if (dialog.contains($('#toast'))) document.body.append($('#toast'));
    dialog.innerHTML = '';
  }
});
document.addEventListener('keydown', e => {
  if (e.key === 'Escape') {
    closePop();
    $('#app').classList.remove('open');
  }
  if (e.target.matches('input,textarea,select') || $('#dialog').open) return;
  if (e.metaKey && e.key === 'k') {
    e.preventDefault();
    go(2);
    $('#search').focus();
  }
});
window.addEventListener('resize', () => {
  closePop();
  if (innerWidth > 860) $('#app').classList.remove('open');
});
matchMedia('(prefers-color-scheme:dark)').addEventListener('change', () => {
  if (cfg) theme();
});
$('#drop').innerHTML = icon('image') + '松开以上传图片';

// Only triggered by the CI switch. All edits stay in memory.
let checkingParser=false;
function smokeTest() {
  try {
    for (let i = 0; i < definitions.length; i++) {
      go(i, false);
      if ($('h1').textContent !== definitions[i][1] || !$('#content').offsetWidth || !$('#content').childElementCount) throw Error('Page ' + i);
    }
    go(3, false);
    handle('provider:imgBed');
    if (!$('[data-bind="folderMode"]') || !$('[data-bind="channel"]')) throw Error('imgBed');
    const old = clone(draft);
    draft.key = false;
    draft.address = 'https://img.example.com/upload?uploadFolder=demo&uploadChannel=telegram&serverCompress=true&autoRetry=false';
    extractBed();
    commitImport();
    handle('toggle:compress');
    const bed = configuration();
    if (bed.upload_url !== 'https://img.example.com/upload' || bed.imgbed.upload_channel !== 'telegram' ||
      bed.imgbed.upload_folder !== 'demo' || bed.imgbed.policy.compress !== false ||
      bed.imgbed.policy.failover !== false) throw Error('imgBed parameter import');
    draft = old;
    handle('provider:通用 HTTP');
    handle('set:response:1');
    if (!$('[data-bind="path"]') || configuration().provider !== 'custom_http') throw Error('HTTP');
    parseDialog();
    if (!$('#dialog').open) throw Error('dialog');
    checkingParser=true;
    draft.path='/data/url';
    draft.testStatus=true;
    draft.code='/code';
    draft.value='0';
    handle('parseNow');
  } catch (error) {
    send('smoke', {
      ok: false,
      detail: String(error)
    });
  }
}
send('ready');
