const input = (k, ph = '', type = 'text', cls = '') => '<input type="' + type + '" class="input ' + cls + '" data-bind="' + k +
    '" value="' + esc(draft[k]) + '" placeholder="' + esc(ph) + '" autocomplete="off" aria-label="' + esc(ph || k) + '">';
const toggle = (k, title) => button('', 'toggle:' + k, '', 'toggle ' + (draft[k] ? 'yes' : ''), 'role="switch" aria-label="' +
    esc(title || k) + '" aria-checked="' + !!draft[k] + '"');
const choose = (k, options) => seg(options, options.indexOf(draft[k]), 'set:' + k);
const pref = (label, desc, ctrl) => '<div class="pref"><div><b>' + label + '</b>' + (desc ? '<div class="small">' + desc +
    '</div>' : '') + '</div><div class="ctrl">' + ctrl + '</div></div>';
const box = (title, rows, action) => part(title, '<div class="formbox">' + rows + '</div>', action);
const sw = (k, label, desc = '') => pref(label, desc, toggle(k, label));
const options = {
  method: ['POST', 'PUT'],
  body: ['表单', '原始图片', 'JSON Base64'],
  response: ['简单路径', '高级映射'],
  format: ['URL', 'Markdown', 'HTML', 'BBCode'],
  policy: ['保留新内容', '强制覆盖'],
  encode: ['PNG', 'WebP 无损'],
  cache: ['仅内存', '磁盘恢复'],
  authType: ['authCode', 'Bearer', '自定义'],
  theme: ['跟随系统', '浅色', '深色']
};
const control = k => choose(k, options[k]);

function pairList(k, label) {
  return '<div style="padding:12px 0 4px;border-top:1px solid var(--line)"><div class="spread" style="margin-bottom:9px"><b style="font-size:13px">' +
      label + '</b>' + button('添加', 'add:' + k, 'plus', 'link i14') + '</div>' + draft[k].map(([name, val], i) => '<div class="pair">' +
      inputPair(k, i, 0, name, '字段名') + inputPair(k, i, 1, val, '值') + ib('cross', 'removePair:' + k + ':' + i, '移除参数', 'i16') +
      '</div>').join('') + '</div>';
}

function inputPair(k, i, j, v, p) {
  return '<input class="input" data-pair="' + [k, i, j].join(':') + '" placeholder="' + p + '" value="' + esc(v) + '" ' +
      (k === 'headers' && j ? 'type="password" autocomplete="off"' : '') + '>';
}

const channels = {'':'服务端选择',telegram:'Telegram',cfr2:'Cloudflare R2',s3:'S3',discord:'Discord',huggingface:'Hugging Face',webdav:'WebDAV'};
const naming = {'':'默认',default:'默认命名',origin:'原文件名',index:'序号',short:'短文件名'};
const bedFields = ['serverCompress','autoRetry','channelName','uploadNameType','namingPolicy'];
const bedKeys = [...bedFields, 'uploadFolder','uploadChannel','authCode'];
function dropdown(k, values, title) {
  const choices = Object.entries(values);
  if (!choices.some(([v]) => v === draft[k])) choices.push([draft[k],draft[k]]);
  return '<select class="input" data-bind="' + k + '" aria-label="' + title + '">' +
    choices.map(([v,label]) => '<option value="' + esc(v) + '"' + (draft[k] === v ? ' selected' : '') +
      '>' + esc(label) + '</option>').join('') + '</select>';
}

function bedParams(address) {
  try { return new URL(address).searchParams; } catch { return null; }
}

// The import is explicit. Keep unrelated parameters byte-for-byte, including their ordering.
function extractBed() {
  const address = draft.address.trim();
  const url = new URL(address);
  const p = url.searchParams;
  if (url.hash || url.username || url.password) throw Error('请检查上传地址');
  if (!bedKeys.some(k => p.has(k))) throw Error('没有可提取的 imgBed 参数');
  for (const k of bedKeys) {
    if (new Set(p.getAll(k)).size > 1) throw Error(k + ' 存在多个值，请先核对');
  }
  for (const k of ['autoRetry','serverCompress']) {
    if (p.has(k) && !['true','false'].includes(p.get(k))) throw Error(k + ' 只支持 true 或 false');
  }
  if (p.has('namingPolicy') && p.get('namingPolicy') !== 'auto') throw Error('请检查 namingPolicy');
  const key = p.get('authCode');
  if (p.has('authCode') && (!key || url.protocol !== 'https:')) throw Error('请使用 HTTPS 并填写有效的 authCode');
  if (draft.key) throw Error('请先移除原凭证，提取后再按需关联');
  const rest = url.search.slice(1).split('&').filter(pair => !bedKeys.includes(decodeURIComponent(pair.split('=')[0])));
  draft.address = address.split('?')[0] + (rest.length ? '?' + rest.join('&') : '');
  if (p.has('uploadChannel')) draft.channel = p.get('uploadChannel');
  if (p.has('uploadFolder')) draft.folder = p.get('uploadFolder');
  if (p.has('serverCompress')) draft.compress = p.get('serverCompress') === 'true';
  if (p.has('autoRetry')) draft.failover = p.get('autoRetry') === 'true';
  if (p.has('channelName')) draft.channelName = p.get('channelName');
  if (p.has('uploadNameType')) draft.nameType = p.get('uploadNameType');
  if (p.has('namingPolicy')) draft.aiNaming = true;
  if (key) {
    draft.header = 'authCode';
    draft.prefix = '';
    draft.authType = 'authCode';
    draft.key = credentialDraft = true;
    send('importKey', {address:draft.address, value:key});
  }
  changed();
  draw(true);
  toast('参数已提取，请核对后保存');
}

function bedQuery(d, before, c) {
  const p = bedParams(d.address);
  const old = c.provider === 'imgbed' ? c.request.query : {};
  const result = {};
  for (const [k,value,changed,needed] of [
    ['serverCompress',String(d.compress),d.compress !== before.compress,!d.compress],
    ['autoRetry',String(d.failover),d.failover !== before.failover,!d.failover],
    ['channelName',d.channelName.trim(),d.channelName !== before.channelName,!!d.channelName.trim()],
    ['uploadNameType',d.nameType,d.nameType !== before.nameType,!!d.nameType],
    ['namingPolicy',d.aiNaming ? 'auto' : '',d.aiNaming !== before.aiNaming,d.aiNaming]
  ]) {
    if (p?.has(k)) {
      if ((changed && p.get(k) !== value) || d.address !== c.upload_url) throw Error('请先从地址提取参数，再修改专用设置');
      if (k in old) result[k] = old[k];
    } else if (needed || (k in old && value)) result[k] = value;
  }
  return result;
}

function providers() {
  let bed = draft.provider === 'imgBed';
  let chooseP = (name, tag, ic, sel) => button('<span class="cloud">' + icon(ic) + '</span><span class="grow"><b>' + name +
      '</b><span class="small">' + tag + '</span></span><span class="pickmark">' + (sel ? icon('check') : '') + '</span>', 'provider:' +
      name, '', sel ? 'selected' : '');
  let address = box('上传目标', pref('上传地址', bed ? '填写 /upload 地址。旧地址可提取参数，授权码在保存后写入钥匙串。' : '填写完整的上传接口地址',
      input('address', 'https://img.example.com/upload', 'url') + (bed ? button('提取参数', 'extractBed', '', 'btn sm') : '')) +
      (bed ? pref('鉴权方式', '授权码使用 authCode 请求头，API Token 选择 Bearer', control('authType')) : '') +
      pref('访问凭证', credentialDraft ? '等待保存到钥匙串' : draft.key ? '已关联钥匙串' : bed ? '可选，密钥不写入上传地址' : '可选，默认使用 Bearer Token', draft.key ? button('更换', 'key', 'lock', 'btn sm') +
      button('移除', 'unlink', '', 'btn sm') : button('关联凭证', 'key', 'lock', 'btn sm')) +
      (bed ? pref('上传目录', '可留空，使用图床默认目录', input('folder', 'screenshots')) + sw('monthly', '按年、月自动归档', '例如 screenshots/2026/12') +
      pref('存储渠道', '指定存储服务，无需在地址里重复填写', dropdown('channel', channels, '存储渠道')) +
      pref('渠道实例', '选填，对应图床配置的 channelName', input('channelName', '自动选择')) +
      sw('compress', 'Telegram 图片压缩', '关闭后按文件发送，保留截图文字细节') +
      sw('failover', '图床自动重试', '渠道失败后允许图床尝试其他渠道，独立于客户端重试') +
      pref('文件命名', '由图床生成文件名', dropdown('nameType', naming, '文件命名')) +
      sw('aiNaming', '自动命名', '使用图床的自动命名策略，需服务端支持') +
      sw('pub', '优先复制公开链接', '未返回 publicUrl 时使用原始链接') : pref('请求方法', '', control('method')) + pref('请求体', '', control('body')) +
      (draft.body === '表单' ? pref('文件字段', '', input('fileField', 'file')) : draft.body === 'JSON Base64' ? pref('图片写入路径', '使用 JSON Pointer', input('pointer', '/image')) +
      pref('JSON 模板', '图片字段需留空，不写入模板', '<textarea class="code" rows="3" data-bind="template">' + esc(draft.template) +
      '</textarea>') : '')));
  let auth = part('鉴权与附加参数', '<div class="formbox">' + pref('请求头' +
      (bed ? '' : '、Query 与表单参数'), '凭证 Header 及请求参数', button(authOpen ? '收起' : '展开', 'auth', authOpen ? 'up' : 'down', 'link i14')) +
      (authOpen ? (!bed || draft.authType === '自定义' ? pref('凭证 Header', '', input('header', 'Authorization')) + pref('认证前缀', 'Bearer 后保留一个空格', input('prefix', 'Bearer ')) : '') +
      pairList('headers', '静态请求头') + (!bed ? pairList('params', 'Query 参数') : '') +
      (bed || draft.body === '表单' ? pairList('fields', '附加表单') : '') : '') + '</div>');
  let parse = bed ? '' : box('响应解析', pref('解析方式', '', control('response')) +
      (draft.response === '简单路径' ? pref('响应路径', '纯文本 URL 可填 text', input('simple', 'json.data.url')) : pref('候选链接路径', '按顺序查找，多个路径用逗号分隔', input('path', '/data/url, /url')) +
      pref('相对链接基址', '返回相对路径时填写', input('base', 'https://img.example.com')) + sw('testStatus', '校验业务状态', '按 JSON 类型精确比较') +
      (draft.testStatus ? pref('状态字段', '', input('code', '/code')) + pref('期望值', '数字 0 和字符串 "0" 不同', input('value', '0')) : '')));
  return '<div class="settings">' + part('选择接口', '<div class="provider">' + chooseP('imgBed', '自建图床专用配置', 'cloud', bed) +
      chooseP('通用 HTTP', '自定义请求和响应解析', 'code', !bed) + '</div>') + address + '<div id="targetNotice">' + targetNotice() + '</div>' +
      auth + parse + box('接口测试', pref('离线解析', '用返回样例验证草稿中的解析规则', button('解析样例', 'parse', 'code', 'btn sm')) + pref('测试上传', '向已保存的 ' +
      esc(host()) + ' 发送 16 × 16 图片，会在图床创建文件', button('测试上传', 'test', 'play', 'btn sm', valid && !dirty ? '' : 'disabled'))) +
      '</div>';
}

function targetNotice() {
  const params = bedParams(draft.address);
  if (draft.provider === 'imgBed' && bedKeys.some(key => params?.has(key))) {
    return notice('地址中已有图床参数。点击「提取参数」可将它们移入表单，并将授权码改由钥匙串管理。', 'warn');
  }
  return (draft.address !== cfg.address || !valid) && draft.address ? notice('保存前请确认新地址和所有附加参数，旧凭证不会自动带入。' +
      (/^http:/i.test(draft.address) ? '该接口使用未加密的 HTTP。' : ''), 'warn') : '';
}

function automation() {
  return '<div class="settings">' + box('图片采集', sw('watch', '自动监听剪贴板', '所有截图和普通复制的图片都会自动上传') +
      sw('watchFolder', '监听截图目录', '需开启自动监听。仅处理目录顶层新增或修改的图片') +
      (draft.watchFolder ? pref('目录路径', '请选择只存放截图的目录', input('dir', '/Users/yourname/Screenshots') +
      ib('folder', 'folder', '选择目录')) : '')) + box('上传后', sw('write', '自动复制链接', '上传成功后，将结果写回剪贴板') +
      (draft.write ? pref('写回策略', draft.policy === '保留新内容' ? '如果复制了新内容，保留当前剪贴板' : '可能覆盖新复制的内容', control('policy')) +
      pref('链接格式', '', control('format')) : '') + sw('notify', '发送系统通知', '在上传成功时通知我')) +
      box('图片与传输', pref('图片编码', '原始 PNG 可直接上传', control('encode')) +
      pref('同时上传', '最多同时处理 4 个任务', '<input type="range" min="1" max="4" value="' + draft.concurrency +
      '" data-bind="concurrency" aria-label="并发任务数"><b id="count">' + draft.concurrency + '</b>') +
      pref('图片大小上限', '单位 MB', input('maxSize', '32', 'number', 'short')) + sw('retry', '自动重试', '仅在连接失败或限流时自动重试')) + '</div>';
}

function general() {
  return '<div class="settings">' +
      box('启动与快捷键', pref('登录时自动启动', login < 0 ? '请从应用程序目录启动后配置' : login === 2 ? '等待系统批准' : '独立系统设置，立即生效', (login >= 0 ? toggle('launch', '登录时自动启动') : '') +
      button('系统设置', 'system', '', 'btn sm')) + sw('tray', '关闭窗口后继续运行', '通过菜单栏重新打开窗口') +
      pref('上传剪贴板', '保存后重启生效，可留空', input('shortcut', 'cmd+shift+u'))) + box('外观', pref('主题', '', control('theme')) +
      pref('强调色', '', '<div class="colors">' + colours.map((c, i) => button('', 'accent:' + i, '', 'swatch ' +
      (draft.accent === i ? 'sel' : ''), 'style="--col:' + c + '" aria-label="' + ['紫色', '蓝色', '绿色', '橙色', '粉色'][i] + '"')).join('') +
      '</div>')) + box('本地数据', sw('history', '保留上传历史', '历史记录仅保存在这台 Mac 上') + (draft.history ? sw('network', '从图床加载预览', '仅按需读取当前 HTTPS 图床的图片，预览不写入磁盘') : '') +
      pref('未完成的任务', draft.cache === '仅内存' ? '退出应用后清除原图' : '仅在本机保存，重启后需手动确认恢复', control('cache')) +
      pref('失败和冻结图片保留时间', '超过时限自动清理原图', input('expires', '10', 'number', 'short') + ' 分钟') +
      pref('内存预算', '单位 MB', input('memory', '128', 'number', 'short')) +
      (draft.cache === '磁盘恢复' ? pref('磁盘预算', '单位 MB', input('disk', '512', 'number', 'short')) : '') +
      pref('历史保留天数', '0 表示不限制', input('retention', '0', 'number', 'short')) +
      pref('每页记录数', '1 至 200', input('pageSize', '50', 'number', 'short')) +
      pref('清空历史记录', '不会删除图床上的文件', button('清空历史', 'clearHistory', '', 'btn red sm'))) + '</div>';
}

function footer() {
  $('#foot').innerHTML = pageId < 3 ? '' : '<span class="small grow cut">' + (dirty ? '有未保存的修改' : '设置已同步') + '</span>' +
      button('撤销修改', 'discard', '', 'btn', dirty ? '' : 'disabled') +
      button('保存设置', 'save', '', 'btn primary', dirty ? '' : 'disabled');
}

function changed() {
  dirty = true;
  footer();
  const test = $('[data-act="test"]');
  if (test) test.disabled = true;
}

// Retain the complete wire object so editing appearance never discards advanced options.
const bodies = ['multipart', 'binary', 'json_base64'];
const themes = ['system', 'light', 'dark'];
const accents = ['purple', 'blue', 'green', 'orange', 'pink'];

function form(c) {
  const m = c.response_map,
    a = c.imgbed,
    r = c.request,
    h = c.history;
  const policy = c.clipboard.copy_policy;
  const p = bedParams(c.upload_url);
  const param = k => p?.get(k) ?? (c.provider === 'imgbed' ? r.query[k] : undefined);
  return {
    provider: c.provider === 'imgbed' ? 'imgBed' : '通用 HTTP',
    address: c.upload_url,
    folder: a.upload_folder,
    channel: a.upload_channel,
    monthly: a.auto_date_folder,
    pub: a.prefer_public_url,
    key: !!c.credential_ref,
    header: c.auth.header,
    prefix: c.auth.prefix,
    headers: Object.entries(c.headers),
    params: Object.entries(r.query),
    fields: Object.entries(r.fields),
    method: c.method,
    body: options.body[bodies.indexOf(r.body)],
    fileField: c.file_field,
    pointer: r.image_pointer,
    template: JSON.stringify(r.json, null, 2),
    response: m ? '高级映射' : '简单路径',
    simple: c.response ?? 'text',
    path: m?.url_paths.join(', ') ?? '/data/url',
    base: m?.base_url ?? '',
    testStatus: !!m?.success,
    code: m?.success?.path ?? '/code',
    value: m?.success ? JSON.stringify(m.success.equals) : '0',
    watch: c.auto_watch,
    watchFolder: !!c.watch_directory,
    dir: c.watch_directory ?? '',
    write: c.copy_to_clipboard && ['smart', 'force'].includes(policy),
    policy: policy === 'force' ? '强制覆盖' : '保留新内容',
    format: options.format.find(v => v.toLowerCase() === c.clipboard.output_format) || 'URL',
    retry: c.auto_retry,
    notify: c.notify_on_success,
    encode: c.image.format === 'png' ? 'PNG' : 'WebP 无损',
    concurrency: c.upload.concurrency,
    maxSize: c.image.max_size_mb,
    history: h.enabled,
    network: h.network_preview ?? (c.provider === 'imgbed'),
    compress: (param('serverCompress') ?? (c.provider === 'imgbed' && c.upload_url ? 'true' : 'false')) === 'true',
    failover: param('autoRetry') !== 'false',
    channelName: param('channelName') || '',
    nameType: param('uploadNameType') || '',
    aiNaming: param('namingPolicy') === 'auto',
    authType: c.auth.header.toLowerCase() === 'authcode' && !c.auth.prefix ? 'authCode' :
      c.auth.header.toLowerCase() === 'authorization' && c.auth.prefix === 'Bearer ' ? 'Bearer' : '自定义',
    retention: h.retention_days,
    pageSize: h.page_size,
    cache: c.cache.mode === 'memory' ? '仅内存' : '磁盘恢复',
    memory: c.cache.memory_limit_mb,
    disk: c.cache.disk_limit_mb,
    expires: c.cache.failed_retention_minutes,
    launch: [1, 2].includes(login),
    tray: c.close_to_tray,
    shortcut: c.hotkey,
    theme: options.theme[themes.indexOf(c.theme_mode)] || '跟随系统',
    accent: Math.max(0, accents.indexOf(c.accent_color))
  };
}

function fields(entries) {
  const result = Object.fromEntries(entries);
  if (Object.keys(result).length !== entries.length) throw Error('请移除重名参数');
  return result;
}

function configuration() {
  const d = draft,
    c = clone(baseConfig),
    bed = d.provider === 'imgBed';
  const before = form(c);
  if (bed && d.address.trim() !== c.upload_url && bedParams(d.address)?.has('authCode')) {
    throw Error('请点击「提取参数」，将地址中的授权码改由钥匙串管理');
  }
  c.provider = bed ? 'imgbed' : 'custom_http';
  c.upload_url = d.address.trim();
  c.method = bed ? 'POST' : d.method;
  c.file_field = bed ? 'file' : d.fileField;
  c.imgbed = {
    upload_folder: d.folder,
    upload_channel: d.channel,
    auto_date_folder: d.monthly,
    prefer_public_url: d.pub
  };
  c.auth = {
    header: d.header,
    prefix: d.prefix
  };
  c.headers = fields(d.headers);
  if (!d.key || credentialDraft) c.credential_ref = null;
  c.request.body = bed ? 'multipart' : bodies[options.body.indexOf(d.body)];
  c.request.fields = c.request.body === 'multipart' ? fields(d.fields) : {};
  c.request.query = bed ? bedQuery(d, before, baseConfig) : fields(d.params);
  c.request.image_pointer = d.pointer;
  try {
    c.request.json = JSON.parse(d.template);
  } catch {
    throw Error('请检查 JSON 请求模板');
  }
  if (!bed && d.response === '高级映射') {
    let success = null;
    if (d.testStatus) {
      let equals;
      try {
        equals = JSON.parse(d.value);
      } catch {
        equals = d.value;
      }
      success = {
        path: d.code,
        equals
      };
    }
    c.response = null;
    c.response_map = {
      ...c.response_map,
      format: 'json',
      success,
      url_paths: d.path === before.path && c.response_map ? c.response_map.url_paths : d.path.split(',').map(x => x.trim()),
      base_url: d.base || null
    };
  } else if (!bed) {
    c.response_map = null;
    if (d.simple !== before.simple || before.response !== d.response) c.response = d.simple;
  }
  c.auto_watch = d.watch;
  c.watch_directory = d.watchFolder ? d.dir : null;
  if (d.write !== before.write || d.policy !== before.policy) {
    c.copy_to_clipboard = d.write;
    c.clipboard.copy_policy = d.policy === '强制覆盖' ? 'force' : 'smart';
  }
  c.clipboard.output_format = d.format.toLowerCase();
  c.notify_on_success = d.notify;
  c.auto_retry = d.retry;
  c.image.format = d.encode === 'PNG' ? 'png' : 'webp';
  c.image.max_size_mb = d.maxSize;
  c.upload.concurrency = d.concurrency;
  Object.assign(c.history, {
    enabled: d.history,
    retention_days: d.retention,
    page_size: d.pageSize
  });
  if (d.network !== (c.history.network_preview ?? bed)) c.history.network_preview = d.network;
  Object.assign(c.cache, {
    mode: d.cache === '仅内存' ? 'memory' : 'disk',
    memory_limit_mb: d.memory,
    disk_limit_mb: d.disk,
    failed_retention_minutes: d.expires
  });
  c.close_to_tray = d.tray;
  c.hotkey = d.shortcut.trim();
  c.theme_mode = themes[options.theme.indexOf(d.theme)];
  c.accent_color = accents[d.accent];
  return c;
}

function save(confirmed = false) {
  const c = configuration();
  const changedUrl = c.upload_url !== saved.upload_url;
  const plain = /^http:/i.test(c.upload_url);
  const old = host(c.upload_url) === '0x0.st';
  if (!confirmed && (changedUrl || plain && !saved.confirm_http || old && !saved.confirmed_legacy_host)) {
    const info = c.upload_url ? '上传目标为 <b>' + esc(c.upload_url.split('?')[0]) + '</b>。请核对地址、请求头、凭证及所有参数。' +
        (plain ? '<br>此接口使用明文 HTTP，图片和凭证可能被他人读取。' : '') + (old ? '<br>这是旧版默认图床，请确认仍要使用。' : '') : '将关闭自动监听并移除请求参数、请求头及凭证引用。';
    return confirmBox('确认变更上传目标？', info, '确认保存', 'saveConfirmed');
  }
  c.confirm_http = plain && (confirmed || saved.confirm_http);
  c.confirmed_legacy_host = old && (confirmed || saved.confirmed_legacy_host);
  send('save', {
    config: c,
    confirmed,
    replace: credentialDraft
  });
}
