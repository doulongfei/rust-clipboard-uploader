// Keep the active endpoint and its authentication separate from global preferences.
let catalog = null, providerDrafts = {}, namingOpen = false, pendingImport = null;
const endpointFields = ('address key header prefix authType headers params fields method body fileField pointer template response simple path base testStatus code value ' +
  'gatewayConfirmed folder folderMode channel monthly pub compress failover channelName followInstance nameType expire preserveName migrated').split(' ');
const emptyBed = {upload_folder:'',upload_channel:'',auto_date_folder:false,prefer_public_url:false};
const channels = {web:'跟随网页默认',telegram:'Telegram',cfr2:'Cloudflare R2',s3:'S3',discord:'Discord',huggingface:'Hugging Face',webdav:'WebDAV'};
const folders = {web:'跟随网页默认',root:'根目录',fixed:'指定目录'};
const naming = {server:'沿用后台策略',web:'跟随网页普通规则',default:'时间前缀 + 文件名',index:'仅数字前缀',origin:'使用上传文件名',short:'短文件名'};
const bedKeys = ['serverCompress','autoRetry','channelName','uploadNameType','namingPolicy','uploadFolder','uploadChannel','authCode','expire','responseFormat','returnFormat'];

function switchProvider(id) {
  if (id === draft.provider) return;
  if (credentialDraft) {
    send('unlink');
    draft.key = credentialDraft = false;
    toast('尚未保存的凭证已清除，切回后需重新关联');
  }
  providerDrafts[draft.provider] = clone(Object.fromEntries(endpointFields.map(k => [k, draft[k]])));
  const blank = form({...baseConfig,provider:id==='imgBed'?'imgbed':'custom_http',upload_url:'',credential_ref:null,
    auth:id==='imgBed'?{header:'authCode',prefix:''}:{header:'Authorization',prefix:'Bearer '},
    headers:{},method:'POST',file_field:'file',imgbed:emptyBed,response:null,response_map:null,
    request:{query:{},fields:{},body:'multipart',json:{},image_pointer:'/image'}});
  for (const key of endpointFields) draft[key] = (providerDrafts[id] || blank)[key];
  if (baseConfig.history.network_preview == null) draft.network = id === 'imgBed';
  draft.provider = id;
  authOpen = namingOpen = false;
  changed();
  draw();
}

function displayAddress(value) {
  return bedParams(value)?.has('authCode') ? value.split('?')[0] : value;
}

function endpoint(value) {
  if (!value.trim()) return '';
  const u = new URL(value.trim());
  if (u.username || u.password || u.hash || !['https:','http:'].includes(u.protocol)) throw Error('请检查图床地址');
  if (u.pathname === '/') u.pathname = '/upload';
  return u.href;
}

function oldName(type, policy) {
  if (policy === 'auto') return type || 'default';
  return !type || type === 'default' ? 'server' : 'legacy:' + type;
}

function bedForm(c, param) {
  const a = c.imgbed, p = a.policy, legacy = c.provider==='imgbed' && !!c.upload_url && !p;
  const folder = a.upload_folder || param('uploadFolder') || '';
  return {
    gatewayConfirmed:false, migrated:!legacy, folder, folderMode:p?.follow_folder?'web':folder?'fixed':'root',
    channel:a.upload_channel || param('uploadChannel') || 'telegram',
    compress:p?.compress ?? (legacy && param('serverCompress') !== 'false'),
    failover:p?.failover ?? (legacy && param('autoRetry') !== 'false'),
    followInstance:!!p?.follow_instance, channelName:p?.instance ?? param('channelName') ?? '',
    nameType:p?.naming || oldName(param('uploadNameType'),param('namingPolicy')),
    expire:p?.expire ?? param('expire') ?? '', preserveName:p?.preserve_name ?? !legacy
  };
}

function cleanFolder(folder) {
  return folder.trim().split('/').filter(Boolean).join('/');
}

function applyBed(c,d,before) {
  const unchanged = !d.migrated && baseConfig.provider==='imgbed' && endpointFields.every(k=>JSON.stringify(d[k])===JSON.stringify(before[k]));
  if (unchanged) return;
  c.upload_url = endpoint(d.address);
  if (bedKeys.some(k => bedParams(d.address)?.has(k))) throw Error('请先导入地址中的图床参数');
  if (c.upload_url.includes('?') && d.address !== baseConfig.upload_url && !d.gatewayConfirmed)
    throw Error('请先通过「导入旧地址」确认额外参数');
  if (d.folderMode==='fixed' && !cleanFolder(d.folder)) throw Error('请输入上传目录或选择根目录');
  c.imgbed = {
    upload_folder:d.folderMode==='fixed'?cleanFolder(d.folder):'', upload_channel:d.channel,
    auto_date_folder:d.monthly, prefer_public_url:d.pub,
    policy:{follow_folder:d.folderMode==='web',follow_instance:d.followInstance,instance:d.followInstance?'':d.channelName.trim(),
      naming:d.nameType,compress:d.compress,failover:d.failover,expire:d.expire,preserve_name:d.preserveName}
  };
  c.request.query = {};
  c.request.json = {};
  c.request.image_pointer = '/image';
  c.response = c.response_map = null;
}

// Only descriptive values enter the dialog. The secret goes directly to the native staging area.
function extractBed() {
  const url = new URL(endpoint(draft.address)), p = url.searchParams;
  const key = p.get('authCode');
  if (p.has('authCode') && (!key || url.protocol !== 'https:' || draft.key || new Set(p.getAll('authCode')).size>1))
    throw Error('请使用 HTTPS 和唯一的授权码，先移除已关联凭证');
  const extra = [...new Set([...p.keys()].filter(k=>!bedKeys.includes(k)))];
  if (extra.some(k=>/^(chunked|merge|cleanup|initChunked|uploadId|totalChunks|sha256|file|url)$/i.test(k)))
    throw Error('地址含有分片、清理或保留参数，无法用于单图上传');
  if (extra.some(k=>/auth|secret|token|password|key|sign/i.test(k))) throw Error('请先移除地址中的敏感参数并使用钥匙串');
  const rest = url.search.slice(1).split('&').filter(x=>x && !bedKeys.includes(decodeURIComponent(x.split('=')[0])));
  const address = url.href.split('?')[0] + (rest.length?'?'+rest.join('&'):'');
  const values = {uploadChannel:draft.channel,uploadFolder:draft.folderMode==='web'?null:draft.folder,serverCompress:String(draft.compress),
    autoRetry:String(draft.failover),channelName:draft.channelName,expire:draft.expire};
  const selections = {};
  let rows = '';
  for (const field of bedKeys) {
    if (!p.has(field) || field==='authCode') continue;
    const choices = [...new Set(p.getAll(field))];
    if (['autoRetry','serverCompress'].includes(field) && choices.some(v=>!['true','false'].includes(v))) throw Error('请检查上传开关值');
    if (field==='uploadChannel' && choices.some(v=>!Object.hasOwn(channels,v) || v==='web')) throw Error('未知存储渠道');
    if (field==='namingPolicy' && choices.some(v=>v!=='auto')) throw Error('无法识别命名策略');
    if (field==='uploadNameType' && choices.some(v=>!['ai','origin','index','short','default'].includes(v))) throw Error('无法识别命名方式');
    if (['returnFormat','responseFormat'].includes(field)) {
      rows += pref(field,'使用标准对象响应','自动处理');
      continue;
    }
    // A dedicated control or a legacy query may disagree with the pasted address.
    const alternatives=[values[field]];
    if (baseConfig.provider==='imgbed') alternatives.push(baseConfig.request.query[field]);
    if (field==='uploadNameType' && !['server','web'].includes(draft.nameType)) alternatives.push(draft.nameType.replace(/^legacy:/,''));
    for (const v of alternatives) {
      if (v!=null && !choices.includes(v) && (baseConfig.provider==='imgbed' && baseConfig.upload_url || v)) choices.push(v);
    }
    selections[field] = choices;
    rows += pref(field,choices.length>1?'存在不同值，请选择':'从地址导入',choices.length===1?esc(choices[0]||'留空'):
      '<select class="input" id="import-'+field+'">'+choices.map((v,i)=>'<option value="'+i+'">'+(i?'其他值 · ':'地址 · ')+esc(v||'留空')+'</option>').join('')+'</select>');
  }
  pendingImport = {address,key,selections};
  modal('核对上传参数',notice(esc(address.split('?')[0])) + rows +
    (key?notice('已检测到授权码，保存时写入钥匙串。'):'') +
    (extra.length?notice('确认后将保留网关参数 '+esc(extra.join('、'))+'，请核对其用途。','warn'):'') +
    (p.get('uploadNameType')==='ai'?notice('旧配置强制请求 AI 命名，切换普通规则可取消。','warn'):''),
    cancel()+button('应用到草稿','applyBedImport','','btn primary'));
}

function commitImport() {
  const {address,key,selections} = pendingImport;
  const values = Object.fromEntries(Object.entries(selections).map(([k,v])=>[k,v.length===1?v[0]:v[Number($('#import-'+k).value)||0]]));
  if ('uploadChannel' in values && draft.channel!==values.uploadChannel) {
    draft.channel=values.uploadChannel;
    draft.channelName='';
    draft.followInstance=false;
    draft.compress=false;
  }
  if ('uploadFolder' in values) {
    draft.folder=values.uploadFolder;
    draft.folderMode=draft.folder?'fixed':'root';
  }
  if ('channelName' in values) { draft.channelName=values.channelName; draft.followInstance=false; }
  if ('serverCompress' in values) draft.compress=values.serverCompress==='true';
  if ('autoRetry' in values) draft.failover=values.autoRetry==='true';
  if ('expire' in values) draft.expire=values.expire;
  if (values.uploadNameType || values.namingPolicy) {
    const prior=baseConfig.provider==='imgbed'?baseConfig.request.query:{};
    draft.nameType=oldName(values.uploadNameType || prior.uploadNameType,values.namingPolicy || prior.namingPolicy);
  }
  draft.address=address;
  draft.gatewayConfirmed=draft.migrated=true;
  if (key) {
    Object.assign(draft,{header:'authCode',prefix:'',authType:'authCode',key:true});
    credentialDraft=true;
    send('importKey',{address,value:key});
  }
  pendingImport=null;
  closeModal();
  changed();
  draw(true);
}

function synced() {
  return valid && cfg.provider==='imgBed' && cfg.address===draft.address && cfg.key===draft.key &&
    !credentialDraft && cfg.header===draft.header && cfg.prefix===draft.prefix;
}
function destination() {
  const d=draft, defaults=synced()?catalog?.defaults:null;
  const key=d.channel==='web'?defaults?.defaultUploadChannel:d.channel;
  const folder=d.folderMode==='web'?defaults?.defaultUploadFolder:d.folderMode==='root'?'':d.folder;
  const instance=d.followInstance?defaults?.defaultChannelName:d.channelName;
  const now=new Date();
  const path=folder==null?'目录待确认':[cleanFolder(folder),d.monthly?now.getFullYear()+'/'+String(now.getMonth()+1).padStart(2,'0'):''].filter(Boolean).join('/')||'根目录';
  return [channels[key]||'渠道待确认',instance||'自动分配实例',path,key==='telegram'?(d.compress?'允许压缩':'原图文件'):'',
    d.failover?'允许跨渠道':'不跨渠道'].filter(Boolean).join(' · ');
}

function bedPage(credentials) {
  const d=draft, info=synced()?catalog:null, w=info?.defaults, list=info?.channels;
  const key=d.channel==='web'?w?.defaultUploadChannel:d.channel;
  const choices=Object.fromEntries(Object.entries(channels).filter(([id])=>id==='web'||!list||list[id]?.length));
  if (!choices[d.channel]) choices[d.channel]=(channels[d.channel]||'未知渠道')+'（不可用）';
  const names=list?.[key], expiry=w?.fileExpiry;
  const status=flag=>flag==null?'未知':flag?'已启用':'已关闭';
  const summary=info?[info.checked,w?'已读取网页设置':'网页设置未知',list?'可用渠道 '+Object.values(list).filter(v=>v.length).length+' 个':'渠道未知'].join(' · '):
    synced()?'尚未读取图床设置':'保存连接后可读取网页设置和可用渠道';
  let address='';
  try {address=endpoint(d.address).split('?')[0];} catch {}
  const connection=box('连接',
    pref('图床地址','填写站点根地址或完整的 /upload 地址',
      input('address','https://img.example.com','url','',displayAddress(d.address)))+
    pref('上传接口','<span id="endpoint">'+esc(address||'尚未配置')+'</span>',button('导入旧地址','extractBed','','btn sm'))+
    pref('鉴权方式','没有凭证时不发送认证头。API Token 请选择 Bearer。',control('authType'))+
    credentials+
    pref('图床设置',esc(summary),button('刷新配置','discover','','btn sm',synced()?'':'disabled')))+
    (info?.errors?.length?notice(esc(info.errors.join(' · ')),'warn'):'')+
    (!d.migrated?notice('正在沿用旧版上传规则。更改专用选项后采用新规则，保存前请核对上传参数。','warn'):'');
  const instanceChoices=Object.fromEntries([['','自动分配'],...(names||[]).map(n=>[n,n])]);
  if(d.channelName && !names?.includes(d.channelName)) instanceChoices[d.channelName]=d.channelName+'（待核对）';
  const position=box('上传位置',
    pref('上传目录',d.folderMode==='web'?esc(w?.defaultUploadFolder??'等待网页设置'):'仅在此处设置，无需在地址中重复填写',dropdown('folderMode',folders,'目录来源'))+
    (d.folderMode==='fixed'?pref('指定目录','上传前会去掉首尾和重复的斜杠',input('folder','screenshots')):'')+
    sw('monthly','按年、月自动归档','按入队日期追加 YYYY/MM，重试时保持不变')+
    pref('存储渠道',list?'根据图床返回的可用渠道选择':'可手动指定，网页默认值需联网核对',dropdown('channel',choices,'存储渠道'))+
    (d.channel==='web'?sw('followInstance','跟随网页实例','仅使用同一渠道下的有效实例'):'')+
    (d.followInstance?pref('渠道实例','跟随网页默认',esc(w?.defaultChannelName||'自动分配')):
      names?.length===1 && !d.channelName?pref('渠道实例','当前只有一个可用实例',esc(names[0])):
      pref('渠道实例','指定实例会在上传前核对，最终分配由图床决定',list?dropdown('channelName',instanceChoices,'渠道实例'):input('channelName','自动分配')))+
    (key==='telegram'?sw('compress','Telegram 图片压缩','关闭时按文件发送。达到 10 MiB 时自动关闭。'):'')+
    sw('failover','允许失败后切换存储渠道','图床可能将图片转存到其他服务。客户端重试由「自动化」管理。')+
    pref('预计上传位置','<span id="destination">'+esc(destination())+'</span>',button('查看实际请求','inspect','','btn sm')));
  const modes={...naming};
  if(d.nameType.startsWith('legacy:')) modes[d.nameType]=d.nameType==='legacy:ai'?'旧版 · 强制请求 AI':'旧版固定 · '+naming[d.nameType.slice(7)];
  const timeLabel=v=>v==='forever'?'永久':v.replace(/^(\d+)d$/,'$1 天').replace(/^(\d+)h$/,'$1 小时');
  const times=Object.fromEntries([['','跟随后台'],...(expiry?.enabled && expiry.allowCustom?expiry.options:[]).map(v=>[v,timeLabel(v)])]);
  if (d.expire && !times[d.expire]) times[d.expire]=d.expire+'（待核对）';
  return connection + '<div id="targetNotice">'+targetNotice()+'</div>'+position+
    box('命名与链接',
      pref('后台 AI 策略','仅适用于符合条件的图片，请在图床管理后台修改',
        '命名 '+status(w?.aiAutoNameOnUpload)+'　标签 '+status(w?.aiAutoTagOnUpload))+
      pref('普通文件命名',esc(modes[d.nameType]||'待核对'),button(namingOpen?'收起':'展开','naming','','link'))+
      (d.nameType==='legacy:ai'?notice('旧版配置强制请求 AI 命名，请核对后再保存。','warn'):'')+
      (namingOpen?pref('命名规则','显式规则作为普通命名和 AI 失败时的回退',dropdown('nameType',modes,'命名规则'))+
        sw('preserveName','保留源文件名主体','剪贴板使用时间戳命名。扩展名取决于实际图片编码。'):'')+
      pref('文件有效期','只影响远端文件，不影响本机历史记录',
        (expiry?.enabled && expiry.allowCustom)||d.expire?dropdown('expire',times,'文件有效期'):
          esc(!expiry?'跟随后台 · 状态未知':expiry.enabled?expiry.defaultExpire||'跟随后台':'后台未启用'))+
      sw('pub','优先复制公开链接','公开链接不可用时回退原站链接')+
      pref('网络预览','从原站按需加载，不新增磁盘缓存',button('通用设置','nav:5','right','link i14')));
}

function inspectRequest(info) {
  const sources={
    uploadChannel:draft.channel==='web'?'网页默认':'本机指定',
    uploadFolder:folders[draft.folderMode]+(draft.monthly?' · 按年月归档':''),
    channelName:draft.followInstance?'网页默认':'本机指定',
    uploadNameType:draft.nameType==='web'?'网页普通规则':'本机选择',
    serverCompress:'Telegram 图片压缩',autoRetry:'允许失败后切换存储渠道',
    responseFormat:'图床响应格式',expire:'文件有效期',namingPolicy:'普通命名回退'
  };
  const rows=Object.entries(info.params).map(([k,v])=>pref(esc(k),esc(sources[k]),esc(v))).join('');
  modal('实际请求 · 上传前预览',notice('POST '+esc(info.address))+
    pref('文件字段','multipart/form-data','file · '+esc(info.format.toUpperCase()))+rows+
    notice('按当前草稿和小于 10 MiB 的图片计算。已隐藏凭证和附加参数，未发送文件。'),
    button('完成','close','','btn primary'));
}
