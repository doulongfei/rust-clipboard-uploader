const fs=require('fs'), vm=require('vm'), assert=require('assert')
const code=['icons','settings','imgbed','app'].map(file=>fs.readFileSync('web/'+file+'.js','utf8')).join('\n')
let nodes={};
function elem(k){return nodes[k]??={id:k.slice(1),dataset:{},innerHTML:'',addEventListener(){},style:{setProperty(){},removeProperty(){}},append(){},remove(){},scrollTop:0,classList:{toggle(){},remove(){},add(){}},showModal(){this.open=true},close(){this.open=false},getBoundingClientRect(){return {width:80,height:24,right:1000,top:560,bottom:584,left:920}},contains(){return false}}}
const document=elem('document');document.body=elem('body');document.documentElement=elem('root');document.querySelector=elem;document.createElement=elem;
const ctx={elem,document,URL,window:elem('window'),innerWidth:1440,innerHeight:900,matchMedia:()=>({matches:false}),setTimeout(){},clearTimeout(){},setInterval(){},clearInterval(){},console,assert};
vm.createContext(ctx)
let sent=[];ctx.sent=sent;ctx.window.webkit={messageHandlers:{clipboard:{postMessage:x=>sent.push(x)}}};
document.querySelectorAll=()=>[];ctx.matchMedia=()=>({matches:false,addEventListener(){}});
vm.runInContext(code+`
const initial={provider:'custom_http',upload_url:'https://img.example.com/upload',method:'POST',file_field:'file',auth:{header:'Authorization',prefix:'Bearer '},credential_ref:null,imgbed:{upload_folder:'',upload_channel:'',auto_date_folder:false,prefer_public_url:false},headers:{},response:null,response_map:null,request:{query:{},fields:{},body:'multipart',json:{},image_pointer:'/image'},clipboard:{copy_policy:'smart',output_format:'url'},auto_watch:true,watch_directory:null,copy_to_clipboard:false,notify_on_success:false,auto_retry:true,image:{format:'png',max_size_mb:32},upload:{concurrency:2},cache:{mode:'memory',memory_limit_mb:128,disk_limit_mb:512,failed_retention_minutes:10},history:{enabled:true,thumbnail_enabled:false,page_size:50,retention_days:0},close_to_tray:true,hotkey:'',theme_mode:'system',accent_color:'blue'};
const entry={id:'1',source:'自动',url:'https://img.example.com/abc.png',date:'2026-12-16 14:38',dimensions:[1440,900],thumb:null};
receivePacket({config:initial,state:'监听中',paused:false,login:0,valid:true,reset:true,tasks:[{id:'xyz',state:'失败',label:'12:23   自动  ·  20 × 20  ·  33 KB',reason:'<bad>',url:''}],recent:[entry],history:[entry],page:0,query:'',navigate:0});
assert.deepEqual(configuration(),initial);
let out=[];
const snap=(id)=>{let text=$('#sidebar').innerHTML+$('#bar').innerHTML+$('#content').innerHTML+$('#foot').innerHTML; if(/undefined|NaN|<bad>|设计稿|模拟/.test(text)) throw Error(id);out.push(text)}
for(let i=0;i<6;i++){go(i);snap(i)}
for(let a of ['nav:3','provider:imgBed','provider:通用 HTTP','auth','set:body:2','set:response:0','set:response:1','add:headers','removePair:headers:0','set:method:1','save','nav:4','toggle:watchFolder','toggle:watchFolder','discard','set:encode:1','save','nav:5','set:theme:2','accent:1','save','theme','nav:0','pause:15','resume','disable','enable','nav:1','filter:2','retry:xyz','clearDone','nav:2','layout:1','resetSearch','layout:0']){handle(a,elem('anchor'));snap(a)}
for(let a of ['upload','view:1','format:1:1','close','fileMenu:1','taskMenu:xyz','historyMenu','about','close','tray','subPause','pause:-1','nav:3','key','unlink','yaml','close','test','nav:0','parse','parseNow'])handle(a,elem('anchor'));
console.log(out.length,'render checks,',sent.length,'messages');
// Readback after receiving background updates must preserve settings in progress.
const map={format:'json',success:{path:'/result',equals:'0'},url_paths:['/url','/value/link'],public_url:'/original',src:'/src',file_name:'/name',expires_at:'/expiry',base_url:'https://photos.example.org',error_message:'/error'};
const rich={...initial,credential_ref:'credential_id',response_map:map,request:{...initial.request,json:{fields:{folder:'001'}},body:'json_base64',image_pointer:'/fields/image'},confirm_http:false,confirmed_legacy_host:false};
receivePacket({config:rich,reset:true,valid:true,navigate:3});
assert.deepEqual(configuration(),rich);
handle('toggle:pub');receivePacket({tasks:[]});assert(draft.pub&&dirty);
assert.deepEqual(configuration().response_map,map);
handle('discard');
handle('provider:imgBed');assert.equal(configuration().request.body,'multipart');
assert.equal(configuration().method,'POST');
assert.equal(configuration().file_field,'file');
handle('discard');
draft.headers=[['Authorization','first'],['Authorization','second']];assert.throws(()=>configuration());
handle('discard');
draft.address='http://other.example/upload';const count=sent.length;save();assert.equal(sent.length,count);
assert(elem('#dialog').innerHTML.includes('明文 HTTP'));handle('close');
handle('discard');
handle('nav:2');
const unsafeItem={...entry,url:'https://img.example.com/%3Ciframe%3E',source:'<script>',date:'<img> 14:23'};
receivePacket({recent:[unsafeItem],history:[unsafeItem],query:'',page:0});
assert(!historyResults().includes('<iframe>'));assert(!historyResults().includes('<script>'));assert(!historyResults().includes('<img>'));
assert(fmt('https://img.example/a&b','HTML').includes('&amp;'));
assert(fmt('https://img.example/a[b]','BBCode').includes('a%5Bb%5D'));
assert(fmt('https://img.example/<hi>','Markdown').includes('%3Chi%3E'));
handle('view:1');assert(elem('#dialog').innerHTML.includes('在浏览器打开'));handle('close');
handle('nav:3');handle('parse');elem('#jsontext').value='{"code":0,"data":{"url":"https://img.example.com/file/alpine.png"}}';
handle('parseNow');assert.equal(sent.at(-1).action,'parse');
receivePacket({parsed:'https://img.example.com/file/alpine.png'});assert(elem('#parsed').textContent.includes('alpine.png'));
console.log('PASS: config round-trip, editing during upload, provider switch, duplicate fields, target confirmation, history escaping, link formats, parser messages');

const bed={...initial,provider:"imgbed",upload_url:"https://img.example.com/upload?serverCompress=true&authCode=fixture&uploadChannel=telegram&autoRetry=true&uploadFolder=demo",imgbed:{...initial.imgbed,upload_folder:"demo",upload_channel:"telegram"}};
receivePacket({config:bed,reset:true,valid:true,navigate:3});
assert.deepEqual(configuration(),bed);
assert(cfg.network);
assert(previewable({...entry,url:"https://img.example.com/file/a"}));
assert(!previewable({...entry,url:"https://third.example.com/file/a"}));
assert(!previewable({...entry,url:"https://img.example.com/file/a?auth=xx"}));
assert(!previewable({...entry,url:"https://img.example.com/delete"}));
handle('extractBed');assert(!elem('#dialog').innerHTML.includes('fixture'));handle('applyBedImport');
assert.equal(draft.address,initial.upload_url);
assert.equal(draft.channel,'telegram');
assert.equal(draft.folder,'demo');
assert.equal(draft.header,'authCode');assert.equal(draft.prefix,'');
assert.equal(sent.at(-1).action,'importKey');
assert.equal(sent.at(-1).value,'fixture');
assert(!JSON.stringify(configuration()).includes('fixture'));
handle('toggle:compress');
let migrated=configuration();
assert.deepEqual(migrated.request.query,{});assert.equal(migrated.imgbed.policy.compress,false);
assert.equal(migrated.upload_url,initial.upload_url);
receivePacket({config:migrated,reset:true,valid:true,navigate:3});
assert.deepEqual(configuration(),migrated);
handle('toggle:failover');assert.equal(configuration().imgbed.policy.failover,false);
handle('toggle:network');assert.equal(configuration().history.network_preview,false);
handle('reparse:abc');assert.equal(sent.at(-1).action,'reparse');
assert(taskRow({id:'x',state:'解析失败'}).includes('reparse:x'));
assert(!taskRow({id:'x',state:'解析失败'}).includes('retry:x'));
console.log("PASS: legacy mode, import, authCode header, API deduplication, compression, same-origin previews and reparse action");

receivePacket({config:rich,reset:true,valid:true,navigate:3});
draft.headers=[['X-Private','private-fake-123']];
handle('provider:imgBed');
assert(!draft.key && !draft.address && !draft.compress && !draft.failover);
draft.address='https://img.example.com';
const isolated=configuration();
assert.equal(isolated.upload_url,initial.upload_url);
assert.equal(isolated.response_map,null);
assert.deepEqual(isolated.request.json,{});
assert.deepEqual(isolated.headers,{});
handle('provider:通用 HTTP');
assert(draft.key);
assert.equal(configuration().headers['X-Private'],'private-fake-123');
assert.deepEqual(configuration().response_map,map);
handle('provider:imgBed');
assert.equal(draft.address,'https://img.example.com');
draft.address=initial.upload_url+'?uploadFolder=a&uploadFolder=b&authCode=private-fake-123';
assert(!providers().includes('private-fake-123'));
handle('extractBed');handle('close');
assert(draft.address.includes('uploadFolder=b'));
handle('extractBed');elem('#import-uploadFolder').value='1';handle('applyBedImport');
assert.equal(draft.folder,'b');
assert(!JSON.stringify(configuration()).includes('private-fake-123'));
receivePacket({config:migrated,reset:true,valid:true,navigate:3});
draft.folder='unfinished';changed();
receivePacket({catalog:{checked:'11:03',channels:{telegram:['A','B'],s3:['only']},defaults:{
  aiAutoNameOnUpload:true,aiAutoTagOnUpload:false,defaultUploadChannel:'s3',
  fileExpiry:{enabled:true,allowCustom:true,options:['7d','forever']}}}});
assert.equal(draft.folder,'unfinished');
assert(providers().includes('命名 已启用'));
assert(providers().includes('7 天'));
assert(!providers().includes('aiNaming'));
draft.channel='web';draft.followInstance=true;
assert(!providers().includes('data-act="toggle:compress"'));
assert(destination().includes('S3'));
const remote={...entry,url:'https://cdn.example.com/a',preview:'https://img.example.com/file/a'};
assert(previewable(remote));
assert(!previewable({...remote,expires:'123'}));
assert(!previewable({...remote,preview:'https://another.example.com/file/a'}));
console.log("PASS: draft isolation, import cancellation, conflict resolution, live metadata and expiry");
`,ctx)
