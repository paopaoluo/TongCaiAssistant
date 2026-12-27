'use strict';
(()=>{
 const T=MTO,IO=TableIO,lib=window.BASELIB,api=window.chrome?.webview;
 const $=(q,r=document)=>r.querySelector(q), $$=(q,r=document)=>Array.from(r.querySelectorAll(q));
 const app=$('#app'),popup=$('#popup'),file=$('#file');
 const esc=v=>String(v??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
 const icon=n=>({X:'×',CircleAlert:'!',Clock3:'…',CloudCheck:'✓'}[n]||'');
 const btn=(a,label,ic='',css='',attrs='')=>`<button type="button" data-a="${a}" class="${css}" ${attrs}>${ic?icon(ic):''}${label?'<span>'+esc(label)+'</span>':''}</button>`;
 const ib=(a,label,ic,attrs='')=>btn(a,'',ic,'iconbtn',`title="${esc(label)}" aria-label="${esc(label)}" ${attrs}`);
 const input=(key,v='',ph='',props='')=>`<input name="${key}" value="${esc(v)}" placeholder="${esc(ph)}" maxlength="256" autocomplete="off" ${props}>`;
 const options=(list,value)=>Object.entries(list).map(([k,l])=>`<option value="${esc(k)}" ${value===k?'selected':''}>${esc(l)}</option>`).join('');
 const sel=(key,list,v,attrs='')=>`<select name="${key}" ${attrs}>${options(list,v)}</select>`;
 const lab=(label,html,wide=false)=>`<label class="field ${wide?'wide':''}"><span>${esc(label)}</span>${html}</label>`;
 const pick=(v,k)=>`data-id="${esc(v)}" ${k?'data-k="'+esc(k)+'"':''}`;
 const list=(...cats)=>Object.fromEntries(cats.map(k=>[k,T.categories[k]]));
 const linecats=list('AGZ','BFM','CWT','DGJ','EQT','FFL','GSK','BLT','NUT');
 const extracats=list('PINS','EINS','COAT');
 let rowId='',selectedIndex=0,mini=false,zoom=false;
 let p,r,tab='entry',selected='',dbKey='grades',query='',kind='',sort='input',page=0,linePage=0,
   lastSave='',dirty=false,version=0,history=[],redoes=[],timer,tipTimer,saving=null,persisted=false,errText='',pending=new Map(),seq=0;
 const maxRows=150;
 const settings=createSettings({api,send,save,inform,esc,engine:T});
 const glyph=settings.svg;
 let folded=false;
 let reportVersion=-1,entryReport=null,entryById=new Map(),entryFinders=new Map();
 function report(){
  if(reportVersion!==version||!r){r=T.build(p);reportVersion=version}
  return r;
 }
 function inform(text,err=false){
  const t=$('#tips');t.textContent=text;t.className=err?'visible danger':'visible';clearTimeout(tipTimer);
  tipTimer=setTimeout(()=>t.className='',err?7000:3200);
 }
 function failure(e){const msg=e.message||String(e);if(popup.open&&$('#dlg-error')){$('#dlg-error').textContent=msg;$('#dlg-error').scrollIntoView({block:'nearest'})}else inform(msg,true)}
 window.addEventListener('unhandledrejection',e=>{e.preventDefault();failure(e.reason)});
 window.addEventListener('error',e=>{if(e.error)inform(e.message,true)});
 function send(op,fields={}){
  if(api)return new Promise((resolve,reject)=>{
   const request=String(++seq);
   const timeout=op==='export'?null:setTimeout(()=>{pending.delete(request);reject(Error('本地读写超时，请重试'))},op==='downloadUpdate'?200000:60000);
   pending.set(request,x=>{clearTimeout(timeout);x.error?reject(Error(x.error)):resolve(x.value)});
   api.postMessage({op,request,...fields});
  });
  const read=()=>JSON.parse(localStorage.getItem('tc.projects')||'{}');
  const store=read();
  if(op==='list')return Promise.resolve(Object.values(store).map(({name,no,id,updated,lines,sample})=>({name,no,id,updated,count:lines.length,sample})));
  if(op==='open')return Promise.resolve(JSON.stringify(store[fields.id]||null));
  if(op==='remember'){
   if(!Object.hasOwn(store,fields.id))throw Error('工程不在列表中，请重新打开');
   localStorage.setItem('tc.current',fields.id);return Promise.resolve(true);
  }
  if(op==='load')return Promise.resolve(JSON.stringify(store[localStorage.getItem('tc.current')]||null));
  if(op==='save'){store[fields.id]=JSON.parse(fields.text);localStorage.setItem('tc.projects',JSON.stringify(store));localStorage.setItem('tc.current',fields.id);return Promise.resolve(true)}
  if(op==='export'){
   const el=document.createElement('a');el.download=fields.filename;el.href=URL.createObjectURL(new Blob([fields.bytes]));el.click();
   setTimeout(()=>URL.revokeObjectURL(el.href),2000);return Promise.resolve(true);
  }
  throw Error('此项功能需要桌面版');
 }
 const base64=bytes=>{const blocks=[];for(let j=0;j<bytes.length;j+=24576)blocks.push(btoa(String.fromCharCode(...bytes.subarray(j,j+24576))));return blocks.join('')};
 if(api)api.addEventListener('message',e=>{
  if(e.data?.op==='closing'){(async()=>{try{document.activeElement?.blur();await save();await send('finish')}catch(err){failure(err);send('cancelClose')}})();return}
  const fn=pending.get(e.data?.request);if(fn){pending.delete(e.data.request);fn(e.data)}
 });
 async function download(label,bytes){
  const filename=label.replace(/[\\/:*?"<>|\u0000-\u001f]/g,'_');
  if(typeof bytes==='string')bytes=new TextEncoder().encode(bytes);
  let fields={filename,bytes};
  if(api){
   fields={filename,data:base64(bytes)};
  }
  const ok=await send('export',fields);if(ok)inform('已导出 '+filename);
 }
 function stateLabel(){
  return `<span class="save ${errText?'bad':''}">${icon(errText?'CircleAlert':dirty?'Clock3':'CloudCheck')}${esc(errText|| (dirty?'正在保存':lastSave||'本地工程'))}</span>`;
 }
 function updateLabel(){if($('#save'))$('#save').innerHTML=stateLabel()}
 // Serialize writes and drain changes made while an earlier save was in flight.
 function save(){
  clearTimeout(timer);
  if(saving)return saving;
  if(!dirty||!p)return Promise.resolve();
  saving=Promise.resolve().then(async()=>{
   while(dirty&&p){
    const v=version,id=p.id,text=T.projectText(p);
    await send('save',{text,id});
    if(p.id!==id)return;
    persisted=true;
    if(version===v){dirty=false;lastSave='已保存 '+new Date().toTimeString().slice(0,5);errText='';updateLabel()}
   }
  }).catch(err=>{errText='保存失败，建议备份';updateLabel();throw err}).finally(()=>{saving=null});
  return saving;
 }
 function changed(){
  p.updated=new Date().toISOString();dirty=true;version++;clearTimeout(timer);updateLabel();
  timer=setTimeout(()=>save().catch(failure),450);
 }
 function keepUndo(text){
  if(history.at(-1)!==text)history.push(text);
  while(history.length>24||(history.length>2&&history.length*text.length>18000000))history.shift();
  redoes=[];
 }
 function snapshot(){keepUndo(JSON.stringify(p))}
 function change(fn){
  const prev=JSON.stringify(p),sel=selected;
  try{
   fn();const after=JSON.stringify(p);
   if(after!==prev){
    const next=T.build(p);keepUndo(prev);changed();r=next;reportVersion=version;
   }else reportVersion=-1;
  }catch(e){
   p=JSON.parse(prev);selected=sel;reportVersion=-1;render();throw e;
  }
  render();
 }
 function revert(forward){
  const a=forward?redoes:history,b=forward?history:redoes;if(!a.length)return;
  b.push(JSON.stringify(p));p=JSON.parse(a.pop());hydrate(p);changed();render();
 }
 function loadProject(project,commit=false,stored=false){
  entryReport=null;entryById.clear();entryFinders.clear();entry=[];renderedRows=[];clearTimeout(timer);persisted=stored;p=project;history=[];redoes=[];clip=null;rowClip=null;rawLines='';sourceFile='';filterText='';recordPage=0;sortKey='seq';dirty=false;errText='';version++;lastSave=stored?'已从本地打开':p.sample?'内置示例':'待保存';hydrate(p); selected=p.lines[0]?.id||'';rowId=p.lines[0]?.items[0]?.id||'';selectedIndex=0;mini=false;zoom=false;linePage=0;tab='entry';query='';kind='';page=0;dbKey='grades';if(commit)changed();render();
 }
 const current=()=>tab==='entry'&&entryReport===r&&entryById.get(rowId)?.l.id===selected?entryById.get(rowId).l:p.lines.find(l=>l.id===selected);
 function show(title,body,primary,onconfirm,wide=false){
  if(popup.open)popup.close();
  popup.className=wide?'wideDlg':'';
  popup.innerHTML=`<form id="dlg" novalidate><div class="dialoghead"><h2 id="dialog-title">${esc(title)}</h2>${ib('dismiss','关闭','X')}</div><div class="dialogbody">${body}<p id="dlg-error" role="alert"></p></div>
    <div class="dialogfoot">${btn('dismiss',onconfirm?'取消':'关闭','','plain')}${onconfirm?'<button class="primary" type="submit">'+esc(primary)+'</button>':''}</div></form>`;
  popup.showModal();
  $('#dlg').onsubmit=async e=>{e.preventDefault();if(!onconfirm)return;
   const confirm=$('button[type=submit]',popup);confirm.disabled=true;
   try{const res=await onconfirm(Object.fromEntries(new FormData(e.target))); if(res!==false&&popup.open)popup.close()}
   catch(err){$('#dlg-error').textContent=err.message||String(err);$('#dlg-error').scrollIntoView({block:'nearest'})}
   finally{confirm.disabled=false}
  };
  const first=$('input:not([type=hidden]),textarea',popup);if(first)first.focus();
 }
 function ask(title,message,ok,action){show(title,`<p class="text">${esc(message)}</p>`,ok,action)}
 async function fileChoice(accept,fn){
  file.value='';file.accept=accept;
  file.onchange=async()=>{try{const f=file.files[0];if(!f)return;const max=accept.startsWith('.tcproj')?60:32;if(f.size>max*1000000)throw Error('单文件请控制在 '+max+' MB 以内');await fn(f,await f.arrayBuffer())}catch(err){failure(err)}};
  file.click();
 }

 const menus=[
  ['文件',[['新建工程','new'],['打开工程','open'],['导入原版 DBF 工程','legacy'],['工程信息','meta'],['保存工程','save'],['工程另存为','saveas'],null,['打开示例工程','demo'],['退出','exit']]],
  ['连接CAD管道号',[['读入CAD管道号','import'],['编辑管道号','lines'],['检查管道号','pairs']]],
  ['物料名称定义',[['初始化物料名称表','init-media'],['编辑物料名称表','media']]],
  ['管件定义',[['初始化管件定义表','init-grades'],['编辑管件定义表','grades']]],
  ['阀门选用',[['初始化阀门选用表','init-valves'],['编辑阀门选用表','valves']]],
  ['管道材料统计',[['初始化管段材料表','init-entry'],['输入管段材料','entry'],['生成正式材料表','gen-parts'],['编辑分材料表','parts'],null,['逐管追溯','track'],['待补材料','pending'],['法兰配套核对','fits']]],
  ['保温材料统计',[['保温参数设定','thermal'],['设备保温条件','equipment'],null,['初始化设备隔热材料表','gen-EINS'],['编辑设备隔热材料表','EINS'],['初始化管道隔热材料表','gen-PINS'],['编辑管道隔热材料表','PINS']]],
  ['防腐材料统计',[['管道防腐设定','paint'],['初始化管道防腐表','gen-COAT'],['编辑管道防腐表','COAT']]],
  ['总材料汇总',[['生成总材料表','gen-total'],['编辑总材料表','total'],['总材料表打系数','factors'],['配套与汇总口径','policies']]],
  ['管道特性表定义',[['压力等级表','conditions'],['管道特性表','features']]],
  ['输出结果',[['输出(cad格式)','cad'],['输出(excel格式)','excel']]],
  ['数据库管理',[['项目选库与差异','editions'],['当前项目库核对','lib-report'],null,['管子壁厚管理器','pipes'],['垫片厚度管理器','gaskets'],['螺栓螺母管理器','bolts']]],
  ['辅助功能',[['旧表对账','archive'],['合并表格','merge'],['数据备份','backup'],['恢复备份','restore'],['挂库','attach'],null,['数据检查','issues'],['输出纯文本','text'],['撤销','undo'],['重做','redo'],['使用说明','help']]]
 ];
 const titles={archive:'原版 DBF 阶段对账',pending:'待补材料',fits:'法兰配套核对',entry:'输入管段材料表',parts:'编辑分材料表',total:'编辑总材料表',features:'管道特性表',issues:'数据检查',lines:'管道号表',pairs:'检查管道号',factors:'总材料表系数',
   media:'编辑物料名称表',grades:'编辑管件定义表',valves:'编辑阀门选用表',conditions:'压力等级表',pipes:'管子壁厚管理器',bolts:'螺栓螺母管理器',gaskets:'垫片厚度管理器',
   equipment:'设备保温条件',EINS:'设备隔热材料表',PINS:'管道隔热材料表',COAT:'管道防腐表',thermal:'保温参数设定',paint:'管道防腐设定'};
 const V=(name,parent=document)=>$('[name="'+name+'"]',parent)?.value?.trim()||'';
 const B=(a,t,attrs='')=>btn(a,t,'','',attrs);
 const F=(k,v,ph='',attr='')=>input(k,v,ph,`aria-label="${esc(k)}" ${attr}`);
 const unique=a=>Array.from(new Set(a.filter(Boolean)));
 const combo=(k,values=[],val='',ph='')=>{
  const id='fl'+(++seq);
  return `<span class="combo">${F(k,val,ph,'list="'+id+'"')}<datalist id="${id}">${unique(values).slice(0,1200).map(v=>'<option value="'+esc(v)+'"></option>').join('')}</datalist></span>`;
 };
 const bar=(...args)=>'<div class="bar">'+args.join('')+'</div>';
 const head=(n,prop)=>`<th ${prop||''}>${esc(n)}</th>`;
 const note=t=>`<p class="explain">${esc(t)}</p>`;
 const titleID='材料统计软件';
 const dbTabs=Object.keys(T.fields), publicTabs=['pipes','bolts','gaskets'];
 let rowClip=null,clip=null,selectedTable='',entry=[],renderedRows=[],openMenu=-1,priorTab='',recordPage=0,filterText='',selectId='',focusTag='',quickValues={},suspended=[],sortKey='seq';
 function hydrate(doc){
  doc.equipment??=[];doc.thermal??={};doc.paint??={};doc.adjust??={};doc.features??={};doc.disabledTags??=[];doc.manual??=[];doc.formal??={};doc.catalog??={};doc.specTrace??={};
  doc.name=String(doc.name||'未命名工程');
  if(!Array.isArray(doc.equipment)||!Array.isArray(doc.disabledTags)||!Array.isArray(doc.manual))throw Error('工程附表数据无效');
 }
 const proof=window.PROOF;
 const evidenceTag=(id,field=0)=>{
  const kind=proof[id]?.[field];
  if(!kind||kind==='截图'||(kind==='文字'&&!field))return '';
  return '<small class="proof '+(kind==='新增'?'plus':'assumed')+'" title="'+esc(proof[id][2]+'。'+proof[id][3])+'">'+kind+'</small>';
 };
 function evidenceTable(){
  const all=menus.flatMap(([label,sub])=>sub.filter(Boolean).map(([t,k])=>[label,t,...proof[k]]));
  show('复刻依据与差异',note('13 个一级菜单按 2019 年截图排列。下拉项按截图或操作文字列出，来源于旧手册的名称或所在位置标为“推定”。仅本版提供的入口标为“新增”。')+
   note('部分推定表示窗口有原图，未展示的控件或布局另行补齐。功能逻辑和数据口径请查看最后一列。')+
   '<div class="proofgrid">'+showRecords(['一级菜单','命令','菜单依据','窗口依据','原始依据','复现范围和差异'],all)+'</div>',null,null,true);
 }
 function menuHtml(){
  return `<nav class="menus" role="menubar" aria-label="功能菜单">${menus.map(([label,sub],i)=>`<div class="menu"><button class="topMenu" role="menuitem" aria-haspopup="menu" aria-expanded="false" data-a="menu" data-id="${i}">${esc(label)}</button>
    <div class="drop" role="menu" hidden>${sub.map(opt=>opt?`<button role="menuitem" data-a="cmd" data-id="${opt[1]}" title="${esc(proof[opt[1]][2]+'。'+proof[opt[1]][3])}"><span>${esc(opt[0])}</span>${evidenceTag(opt[1])}</button>`:'<hr>').join('')}</div></div>`).join('')}</nav>`;
 }
 function openDrop(i,force=false){
  if(!force&&i===openMenu)i=-1;
  openMenu=i;
  $$('.menu').forEach((el,j)=>{
   const d=$('.drop',el),b=$('.topMenu',el);b.setAttribute('aria-expanded',i===j?'true':'false');d.hidden=i!==j;
   if(i===j){const rect=b.getBoundingClientRect();d.style.left=Math.max(0,Math.min(rect.left,innerWidth-d.offsetWidth-3))+'px';d.style.top=rect.bottom+'px'}
  });
 }
 function entryTools(){
  if(tab!=='entry')return '';
  return `<div class="entry-actions">
   <span class="live-tag" title="当前管号">${esc(activeRec()?.l.tag||'尚未录入')}</span>
   <label class="fast-find">${glyph('search',14)}<input id="quick-query" aria-label="快速查找管号或材料" placeholder="管号或材料　Ctrl+F" maxlength="120" autocomplete="off">
   <button type="button" data-head="find-next" aria-label="下一个匹配项" title="回车查找，Shift+回车反向查找">${glyph('right',14)}</button></label>
   <button data-head="fold" type="button" aria-pressed="${folded}" title="切换下方录入工具">${glyph('tools',15)}<span>${folded?'展开工具':'收起工具'}</span></button>
  </div>`;
 }
 function findFast(backwards){
  const query=$('#quick-query'),needle=T.code(query?.value);
  if(!needle){query?.focus();return}
  const n=entry.length,start=activeIndex();
  for(let i=1;i<=n;i++){
   const q=entry[(start+(backwards?-i:i)+n)%n];
   if([q.l.tag,q.x.name,q.x.spec,q.x.material,q.x.standard,q.x.note].some(v=>T.code(v).includes(needle))){
    setRow(q.it.id);scrollRow();query.focus({preventScroll:true});query.select();return;
   }
  }
  inform('未找到匹配的管号或材料',true);query.focus();query.select();
 }
 function homePage(){
  const act=(key,name,description,ico)=>`<button data-head="${key}" type="button">${glyph(ico,20)}<b>${name}</b><span>${description}</span></button>`;
  return `<div class="home-start">${settings.mark}<h1>${esc(p.name)}</h1>
   <p>${p.lines.length?'已保存的管段和录入内容仍保留在本工程。':'从管号清单开始，或打开一个已保存的工程。'}</p>
   <div>${act(p.lines.length?'entry':'import',p.lines.length?'继续录入':'导入管号',p.lines.length?p.lines.length+' 个管段':'文本、清单或图纸','folder')}
   ${act('new','新建工程','选择工程材料库','plus')}${act('open','打开工程','查看本机工程与上次存档','log')}</div></div>`;
 }
 function caption(){
  return `<div class="winbar"><span class="ticon"></span><span class="caption">${esc(titles[tab]||'')}</span>${evidenceTag(tab,1)}
   <div class="grow"></div>${entryTools()}${tab==='entry'&&entry.length>maxRows?'<div class="titlepages">'+pages(entry.length,page,'entry')+'</div>':''}<button data-a="min" aria-label="最小化子窗口" title="最小化">─</button><button data-a="zoom" aria-label="最大化或还原子窗口" title="最大化或还原">${zoom?'❐':'□'}</button><button data-a="end" aria-label="关闭子窗口" title="关闭">×</button></div>`;
 }
 function statusbar(){
  return `<div class="status"><span id="position">${positionText()}</span><span>${p.sample?'示例工程　':''}${esc(p.name)}</span><button data-a="cmd" data-id="lib-report" title="查看当前库">${esc(editionLabel())}</button><div class="grow"></div><button class="status-trace" data-a="cmd" data-id="track">逐管追溯</button><button data-a="cmd" data-id="pending" class="${r.held.length?'warn':''}">待补 (${r.held.length})</button><button data-a="evidence" title="查看全部菜单和推定规则">复刻依据与差异</button><button data-a="cmd" data-id="issues" class="${r.issues.length?'warn':''}">数据检查 (${r.issues.length})</button><span id="save">${stateLabel()}</span></div>`;
 }
 function positionText(){return tab==='entry'?'记录 '+Math.max(0,activeIndex()+1)+' / '+entry.length+'　管段 '+p.lines.length:'管段 '+p.lines.length+'　分材料 '+r.usable.filter(x=>x.lineId).length+'　汇总 '+r.totals.length}
 function setTitle(){const t=titleID+'|当前工程：'+(p.sample?'[演示] ':'')+p.name+(p.no?'  '+p.no:'')+'　（统材助手 '+T.version+'）';if(document.title!==t)document.title=t}
 function render(){
  report();setTitle();openMenu=-1;
  let body='';
  if(tab==='entry')body=entryPage();
  else if(['archive','fits','pending'].includes(tab))body=auditPage();
  else if(dbTabs.includes(tab))body=libPage();
  else if(tab==='thermal'||tab==='paint')body=settingPage();
  else if(tab==='factors')body=factorPage();
  else if(tab!=='home')body=tablePage();
  const prevQuery=tab==='entry'?$('#quick-query')?.value||'':'';
  app.innerHTML=settings.header(p)+menuHtml()+`<main id="main">${tab==='home'?homePage():`<section class="child win-${tab} ${zoom?'zoom':''} ${mini?'mini':''}">${caption()}<div class="wincontent">${body}</div></section>`}</main>`+statusbar();
  if($('#quick-query'))$('#quick-query').value=prevQuery;
  scrollRow(false);if(tab==='entry')updateMarkers();if(tab==='equipment')markEquipment();
 }
 function go(k,idx=0){
  popup.close();openDrop(-1);priorTab=tab;tab=k;selectedIndex=idx;recordPage=Math.max(0,Math.floor(idx/maxRows));filterText='';query='';mini=false;zoom=false;kind='';
  if(publicTabs.includes(k))selectedTable=namesFor(k)[0]||'';
  if(k==='entry')page=0;
  render();
 }
 function scrollRow(force=true){
  const zone=$('.sheet-scroll');if(!zone)return;
  const el=$('tr.on',zone);if(!el)return;
  const y=el.offsetTop,b=y+el.offsetHeight;
  const header=zone.querySelector('thead')?.offsetHeight||20;
  if(y<zone.scrollTop+header)zone.scrollTop=Math.max(0,y-header);
  else if(b>zone.scrollTop+zone.clientHeight)zone.scrollTop=force?Math.max(0,y-header-16):b-zone.clientHeight+2;
 }
 function indexEntry(){
  if(entryReport===r)return;
  entry=[];entryById=new Map();entryFinders=new Map();
  for(const l of p.lines)for(const it of l.items){
   const q={l,it,x:T.resolve(l,it,r.index),position:entry.length};
   entry.push(q);entryById.set(it.id,q);
  }
  entryReport=r;
 }
 function suggestions(k){
  if(!entryFinders.has(k)){
   const values=new Set();
   for(const q of entry){
    const value=sampleField(q,k);if(value)values.add(value);
    if(values.size>=1200)break;
   }
   entryFinders.set(k,[...values]);
  }
  return entryFinders.get(k);
 }
 const activeRec=()=>entryById.get(rowId);
 const activeIndex=()=>activeRec()?.position??-1;
 function setRow(id){
  const x=entryById.get(id);if(!x)return;
  rowId=id;selected=x.l.id;
  const pos=activeIndex();
  if(Math.floor(pos/maxRows)!==page)paintEntryPage(Math.floor(pos/maxRows));
  $$('.entry-grid tr.on').forEach(t=>t.classList.remove('on'));$('.entry-grid tr[data-r="'+id+'"]')?.classList.add('on');
  for(const [k,v] of Object.entries({start:x.l.start,end:x.l.end,tag:x.l.tag,joints:x.it.joints})){
   const f=$('.op input[name="'+k+'"]');if(f)f.value=v||'';
  }
  $('#position').textContent=positionText();
  const tag=$('.live-tag');if(tag)tag.textContent=x.l.tag;
 }
 function pages(count,pos=recordPage,mode='records'){
  if(count<=maxRows)return '';
  return bar(B('page','上一页',pick(-1,mode)+(pos===0?' disabled':'')),`<span>第${pos+1}/${Math.ceil(count/maxRows)}页</span>`,B('page','下一页',pick(1,mode)+((pos+1)*maxRows>=count?' disabled':'')));
 }
 const entryColumns=[
  ['管段编号','tag',181],['名称','name',211],['数量','qty',61],['技术规格','spec',151],['公称直径','dn',61],['Pn','pn',61],['材料','material',91],['备注','note',145],
  ['管道等级','grade',75],['序号','pos',44],['物料代号','media',72],['保温代号','ins',66],['单位','unit',54],['单重','weight',62],['总重','sum',64],['管段序号','seq',100],['排序号','cat',65],['保温材料','thermal',115],
  ['连接副数','joints',74],['垫片厚度','gasket',76],['标准号','standard',151]
 ];
 function sampleField(a,k,i=0){
  const {l,it,x}=a;
  if(['tag','media','ins','seq'].includes(k))return l[k];
  if(k==='qty'||k==='weight'||k==='thermal'||k==='gasket'||k==='joints')return it[k]??'';
  if(k==='sum')return it.weight&&it.qty?Number((it.weight*it.qty).toFixed(3)):'';
  if(k==='pos')return i+1;
  if(k==='cat')return T.original(it.cat);
  if(k==='spec'&&!it.spec){if(it.cat==='CWT')return T.normalize(r.index.grade(x.grade)?.弯头代号);if(it.cat==='BFM')return r.index.valve(l.media,x.grade)?.阀门型号||(x.useMedium?r.index.medium(l.media)?.阀门型号:'')||'';return ''}
  if(k==='spec'&&it.spec)return it.spec;
  if(k==='material'&&!it.material)return '';
  if(k==='standard'&&!it.standard)return '';
  return x[k]??it[k]??'';
 }
 const fixedColumns=new Set(['tag','pos','media','ins','seq','cat','sum']);
 const canEdit=(q,k)=>!fixedColumns.has(k)&&(!['joints','gasket'].includes(k)||q.it.cat==='FFL');
 const entryHint=(q,k,v)=>['spec','material','standard'].includes(k)&&!v&&q.x[k]?'正式表将带出 '+q.x[k]:String(v??'');
 function entryRows(){
  let prev=null;
  return entry.slice(page*maxRows,page*maxRows+maxRows).map((q,n)=>{
   const gap=prev&&prev!==q.l.id?'<tr class="spacer"><td></td>'+entryColumns.map(()=>'<td></td>').join('')+'</tr>':'';prev=q.l.id;
   const cells=entryColumns.map(([title,k])=>{
    const v=sampleField(q,k,page*maxRows+n),editable=canEdit(q,k);
    const tip=entryHint(q,k,v);
    const prop=`data-col="${k}" title="${esc(tip)}" class="c-${k}"`;
    return editable?`<td ${prop}><input data-field="${k}" aria-label="${esc(title+' '+(page*maxRows+n+1))}" value="${esc(v)}" maxlength="240" autocomplete="off"></td>`:`<td ${prop}>${esc(v)}</td>`;
   }).join('');
   return gap+`<tr class="${rowId===q.it.id?'on':''}" data-r="${q.it.id}"><td class="marker"></td>${cells}</tr>`;
  }).join('');
 }
 // A normal full-page flip keeps its existing input elements. Short last pages use the template.
 function refillEntryBody(body){
  const records=entry.slice(page*maxRows,(page+1)*maxRows),rows=Array.from(body.querySelectorAll('tr[data-r]'));
  if(rows.length!==records.length||rows.length<maxRows){body.innerHTML=entryRows();return}
  const spacer=body.querySelector('tr.spacer');
  if(!spacer){body.innerHTML=entryRows();return}
  for(let i=0;i<rows.length;i++){
   const tr=rows[i],q=records[i],pos=page*maxRows+i;
   const gap=tr.previousElementSibling;
   if(i&&q.l.id!==records[i-1].l.id){
    if(!gap?.classList.contains('spacer'))tr.before(spacer.cloneNode(true));
   }else if(gap?.classList.contains('spacer'))gap.remove();
   tr.dataset.r=q.it.id;tr.classList.toggle('on',q.it.id===rowId);
   for(let j=0;j<entryColumns.length;j++){
    const cell=tr.cells[j+1],[title,k]=entryColumns[j],value=sampleField(q,k,pos);
    const next=String(value??''),hint=entryHint(q,k,value);
    if(cell.title!==hint)cell.title=hint;
    if(!canEdit(q,k)){
     if(cell.firstElementChild||cell.textContent!==next)cell.textContent=next;
     continue;
    }
    let field=cell.firstElementChild;
    if(!field){
     field=document.createElement('input');field.dataset.field=k;field.maxLength=240;
     field.autocomplete='off';cell.replaceChildren(field);
    }
    if(field.value!==next)field.value=next;
    if(field.defaultValue!==next)field.defaultValue=next;
    field.setAttribute('aria-label',title+' '+(pos+1));
    if(field.dataset.hasEdit)delete field.dataset.hasEdit;
    if(field.classList.contains('badvalue'))field.classList.remove('badvalue');
   }
  }
 }
 function paintEntryPage(next){
  indexEntry();
  page=next;
  const zone=$('.entry-grid'),offset=zone.scrollLeft;
  refillEntryBody($('tbody',zone));
  $('.titlepages').innerHTML=pages(entry.length,page,'entry');
  zone.scrollTop=0;zone.scrollLeft=offset;updateMarkers();
 }
 function entryPage(){
  indexEntry();
  if(!activeRec()){const first=entry.find(q=>q.l.id===selected)||entry[0];rowId=first?.it.id||'';selected=first?.l.id||p.lines[0]?.id||''}
  const rec=activeRec(),l=rec?.l||current()||{};
  page=Math.max(0,Math.floor(activeIndex()/maxRows));
  const colgroup='<colgroup><col style="width:11px">'+entryColumns.map(([t,k,w])=>'<col style="width:'+w+'px">').join('')+'</colgroup>';
  const rows=entryRows();
  const grid=`<div class="sheet-scroll entry-grid"><table class="fox">${colgroup}<thead><tr><th></th>${entryColumns.map(([t])=>head(t)).join('')}</tr></thead><tbody>${rows}</tbody></table>
   ${entry.length?'':`<div class="emptywork">可从“连接CAD管道号”读入管号，或用右侧新增管段号。${B('cmd','读入CAD管道号',pick('import'))}${l.id?B('blank-row','插入空行'):''}</div>`}</div>`;
  const sortOptions=[['seq','管道序号'],['media','物料代号'],['grade','管道等级']].map(([k,n])=>`<label><input type="radio" name="sort" value="${k}" ${sortKey===k?'checked':''}>${n}</label>`).join('');
  const op=`<div class="op"><div class="op-grid"><div class="radios">${sortOptions}</div><div class="stack">${B('duplicate','复制')}${B('copy','复制到...')}</div>
    ${B('sort','排序') }${B('paste','粘贴')}${B('undo','撤销')}${B('del-row','删除')}${B('blank-row','插入空行')}${B('progress','查询当前状态')}
    ${lab('起点',F('start',l.start,'','data-end="start"'))}${lab('终点',F('end',l.end,'','data-end="end"'))}</div>
   <div class="op-pairs">${B('rename-tag','修改当前管号') }${F('tag',l.tag)}${B('add-tag','新增管段号') }${F('newTag')}
    <b>被替换字符</b>${F('from')}<b>替换为</b>${F('to')}${B('replace','全部替换')}<span></span>
    ${B('get-tag','提取管号')}${F('sourceTag')}${B('copy-tag','复制管号内容')}${F('destTag')}
    ${B('clear-rows','全部删除')}<span></span></div>
   <div class="rowrange"><b>自行号</b>${F('lo')}<b>至行号</b>${F('hi')}</div>
   <div class="tagsearch">${B('find-tag','查找管道编号') }${combo('findtag',p.lines.map(x=>x.tag))}</div>
   ${bar(B('item-detail','材料与配套','title="本版新增，核实连接副数与配套件"'),B('cmd','分材料表',pick('parts')))}
   </div>`;
  const g=p.db.grades;
  const quick=[['BFM','阀门名称','型号','插入阀门',p.valves.map(q=>q.阀门名称),p.valves.map(q=>q.阀门型号)],['AGZ','管道名称','材料','插入管道',g.map(q=>q.管子名称),g.map(q=>q.管子材料)],
    ['DGJ','管件名称','规格','插入管件',['大小头','同心异径管','偏心异径管','等径三通','异径三通','四通'],[]],['CWT','弯头名称','规格','插入弯头',g.map(q=>q.弯头名称),g.map(q=>q.弯头代号)],
    ['EQT','其他管件名称','规格','插入其他管件',['过滤器','视镜','阻火器','快装卡箍','焊接端头'],[]],['FFL','法兰名称','PN','插入法兰',g.map(q=>q.法兰名称),g.map(q=>q.PN)]];
  const ins=`<div class="quick">${quick.map(([k,name,an,t,ns,as])=>`<div><b>${name}</b>${combo(k+'n',ns)}<b>${an}</b>${combo(k+'s',as)}${B('quick',t,pick(k))}</div>`).join('')}</div>`;
  const finders=[['name','名称'],['spec','技术规格'],['dn','公称直径'],['material','材料'],['pn','PN'],['note','备注'],['cat','排序号'],['grade','管道等级']];
  const bottom=`<div class="edit-bottom"><div class="finders">${finders.map(([k,name])=>lab(name,combo('find'+k,suggestions(k)))).join('')}
    ${B('find','查找') }${B('first','第一行') }${B('last','最后一行') }${B('cmd','数据检查',pick('issues'))}</div>
   <div class="advanced">${F('rule')}${B('rule','高级替换') }${B('rule-help','高级替换示例')}</div>
   <div class="bulk"><b>管件名称</b>${F('allname','焊接端头')}<b>分类</b>${sel('allcat',Object.fromEntries(Object.keys(linecats).map(k=>[k,k])),'EQT')}<b>技术规格</b>${F('allspec')}<b>管道等级</b>${combo('allgrade',p.lines.map(x=>x.grade))}<b>物料代号</b>${combo('allmedia',p.lines.map(x=>x.media))}
   ${B('insert-all','全部插入') }${B('end','结束')}</div></div>`;
  return `<div class="entry-layout${folded?' tools-collapsed':''}">${grid}${op}${ins}${bottom}</div>`;
 }

 function namesFor(k){return unique([...T.rows(p,k).map(x=>x.表名),...(p.catalog[k]||[])])}
 const nextPrev=()=>[B('move','首行',pick('first')),B('move','上一个',pick('prev')),B('move','下一个',pick('next')),B('move','末行',pick('last'))];
 const commonButtons=()=>[B('preview','预览报表'),B('print','打印报表'),B('end','退出')];
 let filteredRows=null;
 function sheet(columns,data,{widths=[],editable=[],tableClass='',rowHeight=19,fill=0,group=false,cellsOf=row=>row}={}){
  const q=filterText.toUpperCase();
  filteredRows=q?[]:null;
  if(q)data.forEach((row,i)=>{
   if(cellsOf(row,i).some(v=>String(v??'').toUpperCase().includes(q)))filteredRows.push(i);
  });
  const count=filteredRows?.length??data.length;
  recordPage=Math.max(0,Math.min(recordPage,Math.ceil(count/maxRows)-1));
  const start=recordPage*maxRows,items=[];
  for(let pos=start;pos<Math.min(start+maxRows,count);pos++){
   const index=filteredRows?filteredRows[pos]:pos;
   items.push([cellsOf(data[index],index),index]);
  }
  if(!items.some(([,i])=>i===selectedIndex))selectedIndex=items[0]?.[1]??-1;
  const colWidths=columns.map((c,i)=>widths[i]||Math.max(70,c.length*13+12));
  let groupNo=0,groupTag='';
  const body=items.map(([row,idx])=>{
   let groupHeader='';if(group&&row[10]!==groupTag){
    groupTag=row[10];groupNo++;
    groupHeader='<tr class="group-head"><td></td><td>'+groupNo+'</td><td colspan="2">'+esc(groupTag)+'</td>'+columns.slice(3).map(()=>'<td></td>').join('')+'</tr>';
   }
   const cells=row.map((v,j)=>{
    const s=String(v??'');
    return `<td title="${esc(s)}">${editable.includes(j)?`<input value="${esc(s)}" aria-label="${esc(columns[j])} ${idx+1}" data-fieldindex="${j}" maxlength="240">`:esc(s)}</td>`;
   }).join('');
   return groupHeader+`<tr data-index="${idx}" class="${idx===selectedIndex?'on':''}"><td class="marker"></td>${cells}</tr>`;
  }).join('');
  const emptyRow='<tr class="spacer"><td></td>'+columns.map(()=>'<td></td>').join('')+'</tr>';
  return `<div class="sheet-scroll regular ${tableClass}"><table class="fox" style="width:${colWidths.reduce((s,x)=>s+x,11)}px;--rowheight:${rowHeight}px">
  <colgroup><col style="width:11px">${colWidths.map(n=>'<col style="width:'+n+'px">').join('')}</colgroup>
  <thead><tr><th></th>${columns.map(k=>head(k)).join('')}</tr></thead>
  <tbody>${body}${emptyRow.repeat(Math.max(0,fill-items.length))}</tbody></table>
  ${items.length?'':'<div class="no-data">'+(filterText?'没有匹配记录':'暂无记录')+'</div>'}</div>${pages(count)}`;
 }
 const equipKeys=['设备位号','设备名称','直径','直筒高度','椭圆封头','平封头','台数','保温代号','保温厚度','介质温度','封头保温面积','核定面积','核定体积','保护面积','层数'];
 function libPage(){
  const k=tab,isMgr=publicTabs.includes(k),keys=T.fields[k].filter(f=>!isMgr||f!=='表名');
  renderedRows=T.rows(p,k).filter(row=>!isMgr||row.表名===selectedTable);
  const top=k==='media'?[...nextPrev(),B('add-record','插入'),B('drop-record','删除')]:
    k==='conditions'?[B('init','初始化'),B('add-record','插入空行'),B('drop-record','删除行')]:
    k==='valves'?[B('add-record','插入'),B('drop-record','删除')]:[];
  const valueList=renderedRows.map(r=>keys.map(f=>r[f]));
  const cols=keys.map(k=>({'物料代号':tab==='media'?'物料名称':'物料代号','介质状态':tab==='media'?'状态':'介质状态','设计压力':'设计表压','工作压力':tab==='conditions'?'工作表压':'工作压力'}[k]||k));
  const grid=sheet(cols,valueList,{widths:k==='grades'?keys.map(f=>Math.max(50,f.length*12+5)):k==='media'?[61,71,60,68,68,70,71,72,71,91]:k==='valves'?[65,65,70,85,61,82]:keys.map(f=>f==='表名'?240:f==='螺栓螺母表'?245:f.includes('标准')?134:f.includes('名称')?136:f.includes('壁厚')?128:f==='备注'?165:Math.max(67,f.length*13+8)),editable:keys.map((_,i)=>i),fill:isMgr?17:12});
  if(isMgr)return `<div class="manager"><div class="mgr-grid">${grid}</div>
    <div class="mgr-buttons">${B('add-record','插入') }${B('drop-record','删除') }${B('mgr-tables','编辑'+T.labels[k]+'表...')}${B('import-db','导入表格') }${B('xls-current','输出Excel表')}</div>
    <div class="mgr-tools"><b>新表名</b>${F('newTable')}${B('make-table','新建')}<span>表名首位不能是数字</span>
    <b>选择已有表</b>${sel('table',Object.fromEntries(namesFor(k).map(n=>[n,n])),selectedTable,'aria-label="选择已有表"')}${B('end','退出')}</div></div>`;
  const low=k==='grades'?[...nextPrev(),B('copy-lib','复制到...'),B('paste-lib','粘贴'),B('add-record','插入行'),B('drop-record','删除行'),B('clear-lib','全部清空')]:[B('edit-record','编辑当前行')];
  return `<div class="stdpage libpage">${bar(...top,B('xls-current','输出excel表'),B('import-db','导入表格'),'<div class="grow"></div>',F('filter',filterText,'查找记录'),B('filter','查找'),B('reset-filter','全部'))}
   ${grid}<div id="lib-form">${libForm()}</div>
   ${bar(...low,B('undo','撤销'),...commonButtons())}
   ${note(({grades:editionLabel()+'。请按项目核实等级，点底部库名可检查空引用和同 DN 多规格。',conditions:'压力单位 MPa，温度单位 ℃。不自动采用旧版设计及试验压力系数。',media:'工作压力单位 MPa，温度单位 ℃。阀门初选可带入新建的阀门选用表。',valves:'同一物料代号和管道等级对应一条选用记录。'})[k])}</div>`;
 }
 function libForm(){
  if(!['grades','media'].includes(tab))return '';
  const row=renderedRows[selectedIndex];if(!row)return '';
  const keys=T.fields[tab],nameMap={管子壁厚表:'pipes',螺栓螺母表:'bolts',垫片名称:'gaskets'};
  const parts=keys.map(k=>{
   const recs=unique([...T.rows(p,tab).map(r=>r[k]),...(nameMap[k]?namesFor(nameMap[k]):[])]);
   return `<label class="pick-field"><span>${esc(k)}</span>${combo('lib-'+k,recs,row[k])}</label>`;
  });
  return `<div class="lib-fields">${parts.join('')}</div>`;
 }
 function columnsFor(k){
  return ({lines:['序号','管段编号','物料代号','管段序号','公称直径','管道等级','保温代号','起点','终点'],
   pairs:['物料代号','管道等级','管段数','检查结果'],issues:['状态','管段编号','分类','检查项目','说明'],
   equipment:['设备位号','设备名称','直径mm','直筒高度mm','椭圆封头个数','平封头个数','设备台数','保温代号','保温厚度mm','介质温度℃','封头面积m²/台','核定总面积m²','核定总体积m³','核定保护面积m²','隔热层数'],
   parts:['序号','名称','技术规格','材料','数量','单位','单重','总重','备注','公称直径','管段编号','等级','Pn','等级或处理','来源'],
   total:['序号','名称','技术规格','材料','数量','单位','单重','总重','备注','公称直径','管道等级','Pn','等级或处理','原数量','系数','来源数'],
   features:['管段编号','起点','终点','物料代号','管道等级','公称直径','保温代号','管道规格','介质名称','介质状态','工作压力','工作温度','设计压力','设计温度','压力管道代号','隔热材料','隔热厚度','内外防护','试验介质','试验压力','焊缝检测','泄漏试验','清洗介质','流程尾号','备注']})[k]||['管号或位号','名称','技术规格','材料','数量','单位','标准号','备注'];
 }
 function asRows(k){
  if(k==='lines')return p.lines;
  if(k==='issues')return r.issues.filter(x=>kind==='error'?x.level==='error'&&x.code!=='MISSING_QTY':kind==='review'?x.level==='review':kind==='missing'?x.code==='MISSING_QTY':true);
  if(k==='features')return r.features;
  if(k==='parts')return IO.orderedDetails(p,r);
  if(k==='total')return r.totals.filter(x=>!p.hideZeros||x.adjusted!==0);
  if(k==='equipment')return p.equipment;
  if(k==='pairs'){
   const grouped=new Map();for(const l of p.lines){let key=l.media+' / '+l.grade;let obj=grouped.get(key)||{media:l.media,grade:l.grade,count:0};obj.count++;grouped.set(key,obj)}
   return Array.from(grouped.values()).sort((a,b)=>a.media.localeCompare(b.media));
  }
  return p.extra.filter(x=>x.cat===k);
 }
 function dataCells(k,x,i){
  if(k==='lines')return [i+1,x.tag,x.media,x.seq,x.dn,x.grade,x.ins,x.start,x.end];
  if(k==='pairs')return [x.media,x.grade,x.count,!r.index.grade(x.grade)?'未建管道等级':!r.index.medium(x.media)?'未定义物料':'已有定义'];
  if(k==='issues')return [x.level==='error'?'缺失或错误':'待核',x.tag,T.categories[x.cat]||'',x.code,x.msg];
  if(k==='features')return ['tag','start','end','media','grade','dn','ins',...columnsFor(k).slice(7)].map(t=>x[t]);
  if(k==='equipment')return equipKeys.map(t=>x[t]);
  if(k==='parts'||k==='total'){
   const q=k==='total'?x.adjusted:x.qty;
   return [k==='parts'?'':i+1,x.name,x.spec,x.material,q,x.unit,x.weight||'',x.weight?Number((q*x.weight).toFixed(3)):'',[x.standard,x.note].filter(Boolean).join(' '),x.dn,...(k==='parts'?[x.tag]:[]),x.grade,x.pn,x.strength,...(k==='total'?[x.qty,x.factor,x.sources.length]:[x.ref])];
  }
  return ['tag','name','spec','material','qty','unit','standard','note'].map(c=>x[c]);
 }
 function formalControls(){
  const finders=[['name','名称'],['spec','技术规格'],['material','材料'],['note','备注'],['cat','排序号'],['dn','公称直径']];
  return '<div class="parts-tools">'+
    bar(B('part-find-tag','查找管道号'),combo('partTag',p.lines.map(l=>l.tag)),'将字符串',F('formalFrom'),'替换为',F('formalTo'),B('formal-replace','全部替换'),B('copy-final','复制到...'),B('paste-final','粘贴'),B('drop-record','剪切'),B('add-record','插入空行'))+
    bar(...finders.map(([k,n])=>lab(n,combo('part-'+k,renderedRows.map(x=>x[k])))),B('part-find','查找'),B('move','第一行',pick('first')),B('move','最后一行',pick('last')),B('undo','撤销'))+
    bar(F('partRule','','例：REPLACE ALL 备注 WITH "待核" FOR ALLTRIM(排序号)=="BFM"','class="grow"'),B('formal-rule','高级替换'),B('part-example','高级替换说明'))+
    bar(B('edit-record','编辑当前行'),B('trace','查看来源'),B('reset-record','恢复计算值'),B('xls-current','输出excel表'),B('preview','预览报表'),B('print','打印报表'),'<div class="grow"></div>',B('omit-bolts',p.hideDetailedBolts?'恢复螺栓螺母':'隐藏螺栓螺母'),B('end','退出'))+'</div>';
 }
 function tablePage(){
  renderedRows=asRows(tab);
  const cols=columnsFor(tab);
  const widths={lines:[44,186,70,90,70,70,65,120,120],pairs:[85,85,65,150],issues:[87,194,100,152,463],parts:[53,211,170,112,82,61,63,63,191,78,182,75,65,100,285],total:[50,188,182,101,74,60,65,65,180,73,75,60,90,74,62,67]};
  const edits=tab==='lines'?[1,7,8]:tab==='equipment'?cols.map((_,i)=>i):Object.hasOwn(extracats,tab)?cols.map((_,i)=>i):[];
  const grid=sheet(cols,renderedRows,{cellsOf:(x,i)=>dataCells(tab,x,i),group:tab==='parts',widths:widths[tab]||cols.map((_,i)=>i===0?164:103),editable:edits,fill:14});
  if(tab==='parts')return '<div class="stdpage">'+note('如果修改管道的技术规格，公称直径也要相应修改。双击行可调整正式表。')+grid+formalControls()+'</div>';
  let actions=[],desc='';
  if(tab==='lines')actions=[B('add-record','插入行'),B('cut-tag','剪切'),B('paste-tag','粘贴'),B('drop-record','删除'),B('refresh','刷新'),B('tag-seq','按管段序号排序'),B('tag-media','按物料名称排序')];
  if(tab==='pairs')desc='通过检查物料代号和管道等级的匹配关系，看是否有错误。如有错误，请到编辑管道号表中修改。';
  if(tab==='issues'){
   desc='未填量 '+r.draft.filter(x=>x.status==='blank').length+' 行，明确零量 '+r.draft.filter(x=>x.status==='zero').length+' 行。下方可以只看影响出表的问题。';
   actions=[sel('checkFilter',{'':'全部检查',error:'错误（不含空白量）',missing:'仅未填数量',review:'待复核提示'},kind,'aria-label="核对范围"'),B('issue','定位记录'),B('refresh','重新检查'),B('cmd','待补材料',pick('pending')),B('cmd','输入管段材料',pick('entry'))];
  }
  if(tab==='features'){actions=[B('init-features','初始化'),B('edit-record','编辑'),B('drop-nonpressure','删除非压力管道'),B('all-features','恢复全部管段')];desc='压力单位 MPa，温度单位 ℃。空白工况须按工程条件补录。'}
  if(tab==='parts'||tab==='total'){
   desc=groupModes[p.grouping||'strict']+'。不含 '+r.held.length+' 行待补材料。双击行可调整，查看来源可追溯到管段。';
   actions=[B('edit-record','编辑当前行'),B('trace','查看来源'),B('add-record','插入空行'),B('copy-final','复制到...'),B('paste-final','粘贴'),B('drop-record','剪切'),B('reset-record','恢复计算值'),
    tab==='parts'?B('omit-bolts',p.hideDetailedBolts?'恢复螺栓螺母':'删除螺栓螺母'):B('hide-zero',p.hideZeros?'显示零值':'删除零值')];
  }
  if(tab==='equipment'||Object.hasOwn(extracats,tab)){
   desc=tab==='equipment'?'尺寸 mm，封头面积按单台填。保护面积留空按展开面积估算，填 0 不计保护层。重复位号暂停计算。':r.stale.includes(tab)?'来源已变化。原计算行仅供对照，预览、导出和汇总已排除这些行。请刷新计算。':'按项目条件生成参考量。双击可编辑，手工新增行在刷新计算时保留。';
   actions=[B('import-extra','导入数据'),B('edit-record','编辑当前行'),B('copy-extra','复制到'),B('paste-extra','粘贴'),B('add-record','插入行'),B('drop-record','剪切'),B('clear-extra','清空')];
   if(tab!=='equipment')actions.push(B('recalc','刷新计算'),B('aux-audit','计算依据'));
  }
  return `<div class="stdpage">${desc?note(desc):''}${grid}
    ${bar(F('filter',filterText,'查找管号或内容'),B('filter','查找'),B('reset-filter','全部'),B('move','第一行',pick('first')),B('move','最后一行',pick('last')),B('xls-current','输出excel表'),B('undo','撤销'))}
    ${bar(...actions,...commonButtons())}</div>`;
 }

 function settingPage(){
  const t=p.thermal,c=p.paint;
  const field=(title,k,v)=>lab(title,F(k,v[k]));
  if(tab==='paint')return `<form class="parameters" data-settings="paint"><div class="settings-row">
   ${p.version>=2?lab('单耗口径',sel('rateUnit',{kg:'kg/m² · 已含全部遍数',g:'g/m²/层 · 另填层数'},c.rateUnit||'kg'),true):''}
   ${field('防锈底漆名称','primer',c)}${field('底漆单耗','primerRate',c)}
   ${field('面漆名称','finish',c)}${field('面漆单耗','finishRate',c)}
   ${p.version>=2?field('底漆层数（克制）','primerLayers',c)+field('面漆层数（克制）','finishLayers',c):''}</div>
   ${p.version>=2?'<label><input type="checkbox" name="skipInsulatedFinish" '+(c.skipInsulatedFinish?'checked':'')+'> H / C 绝热管只计底漆（原样本观察，按项目确认）</label>':''}
   ${note(p.version>=2?'按所选单耗口径计算。克制乘层数后除以 1000，千克制不重复乘层数。':'兼容 1.0。合计单耗 kg/m²，已含设计涂刷遍数。')}
   <div class="scope"><label><input type="checkbox" name="allPaint" ${c.allPaint?'checked':''}> 全部管段</label>${p.lines.map(l=>`<label><input type="checkbox" name="coatLine" value="${l.id}" ${(c.lines||[]).includes(l.id)?'checked':''}>${esc(l.tag)}</label>`).join('')}</div>
   ${bar(B('apply-settings','保存设定'),B('end','退出'))}</form>`;
  const block=(name,k)=>`<div class="thermal-tier"><div>${field(name+'材料名称',k+'name',t)}</div><div><b>DN小于等于</b><b>层厚度 mm</b>
    ${F(k+'1',t[k+'1'])}${F(k+'t1',t[k+'t1'])}${F(k+'2',t[k+'2'])}${F(k+'t2',t[k+'t2'])}<span>大于第二档</span>${F(k+'t3',t[k+'t3'])}</div></div>`;
  return `<form class="parameters thermal" data-settings="thermal"><div class="thermals">${block('管道保温','h')}<div>${field('设备保温材料名称','ehot',t)}${field('设备保冷材料名称','ecold',t)}</div>
   ${block('管道保冷','c')}<div class="settings-row">${field('设备保护层名称','ecover',t)}${field('厚度 mm','ecoat',t)}${field('管道保护层名称','pcover',t)}${field('厚度 mm','pcoat',t)}</div></div>
   ${note('按管号中的 H、C 代号分档，实际厚度由项目确定。直管、筒体和外护层按几何量估算，不含伴热放大、搭接与损耗。')}
   ${bar(B('apply-settings','保存设定'),B('end','退出'))}</form>`;
 }
 function factorCount(){
  const n=Object.keys(p.factorDraft||{}).length;
  return n?n+' 项待应用，已暂存到工程，应用前总量保持不变。':'按材料原名称与材质分组，范围 1.000 至 1.100。';
 }
 function factorPage(){
  renderedRows=Array.from(new Map(r.totals.map(x=>[x.factorKey,x])).values());
  const grid=sheet(['原名称','材料','待应用系数','现用系数'],renderedRows.map(x=>[...JSON.parse(x.factorKey),p.factorDraft?.[x.factorKey]??x.factor,x.factor]),{widths:[222,120,100,88],editable:[2],fill:17});
  return '<div class="stdpage">'+grid+'<p id="factor-info" class="explain">'+factorCount()+'</p>'+
    bar(B('reset-factors','初始化'),B('factor-apply','总材料表乘系数'),B('factor-discard','放弃待应用'),B('end','退出'))+'</div>';
 }
 function collectRecord(){
  if(!renderedRows[selectedIndex])throw Error('请先选一条记录');
  return renderedRows[selectedIndex];
 }
 function fieldDialog(title,keys,row,done,labels={},hints={}){
  const body=`<div class="fields">${keys.map(k=>lab(labels[k]||k,hints[k]?combo(k,hints[k],row[k]):F(k,row[k]))).join('')}</div>`;
  show(title,body,'确定',v=>done(Object.fromEntries(keys.map(k=>[k,T.trim(v[k])]))),keys.length>=8);
 }
 async function projectDialog(mode){
  await save();
  const proto=mode==='new'?{name:'',revision:'A'}:p,cp=mode!=='meta';
  const fields=lab('工程名称',F('name',mode==='saveas'?p.name+' 副本':proto.name,'请输入工程名称'),true)+lab('工程编号',F('no',proto.no))+lab('版次',F('revision',proto.revision))+lab('设计人',F('designer',proto.designer))+(mode==='new'?pickDb('installed')+fitPick(T.defaultPolicy||'observed')+groupPick('strict'):'');
  show(({new:'新建工程',meta:'工程信息',saveas:'工程另存为'})[mode],`<div class="fields">${fields}</div>${mode==='new'?'<div id="newdb">'+dbNote('installed')+'</div>':note('当前库　'+editionLabel())}${note(cp?'工程独立保存在当前用户的本地目录，可在“打开工程”中切换。':'修改这里的工程信息不会更改管段数据。')}`,'确定',async v=>{
   if(!v.name.trim())throw Error('工程名称不得为空');
   if(v.name.length>80)throw Error('工程名称请控制在 80 字内');
   if(cp){
    const q=mode==='new'?T.newProject(v.name,v.edition,v.policy):T.copy(p);
    if(mode==='new')q.grouping=v.groupMode;
    Object.assign(q,{no:v.no,designer:v.designer,revision:v.revision,name:v.name.trim(),id:T.uid(),sample:mode==='saveas'&&p.sample});
    await createCopy(q);
   }else change(()=>Object.assign(p,v,{name:v.name.trim()}));
   await save();
   if(mode==='new'){go('home');inform('工程已建立，可通过“连接CAD管道号”读入管号')}
  });
  if(mode==='new')$('[name=edition]',popup).onchange=e=>{$('#newdb').innerHTML=dbNote(e.target.value);$('[name=policy]',popup).value=e.target.value==='patch'||T.isPublicDemo?'explicit':'observed'};
 }
 async function openProjects(){
  await save();
  const arr=await send('list');arr.sort((a,b)=>String(b.updated).localeCompare(String(a.updated)));
  const rows=arr.map((q,i)=>{
   const date=new Date(q.updated),time=Number.isNaN(date.valueOf())?'':date.toLocaleString('zh-CN',{hour12:false});
   return '<label><input type="radio" name="choose" value="'+esc(q.id)+'" '+(!i?'checked':'')+'><span>'+esc(q.name)+(q.sample?' [示例]':'')+(q.damaged?' · 当前文件无法读取':'')+'</span><span>'+esc(q.no)+'　'+q.count+' 条</span><small>'+esc(time)+'</small></label>';
  });
  show('打开工程','<div class="projects">'+(rows.join('')||note('尚无保存的工程。可以先新建工程或从备份恢复。'))+'</div>'+
    '<div id="recovery"></div>'+bar(B('cmd','新建工程',pick('new')),B('cmd','从备份恢复',pick('restore')),B('cmd','打开示例工程',pick('demo'))),
    '打开',async v=>{
     const row=arr.find(x=>x.id===v.choose);if(!row)throw Error('请选择本地工程');
     const copy=!!$('[name=previous]',popup)?.checked;
     if(row.damaged&&!copy)throw Error('当前文件无法读取，请使用外部工程备份。');
     const q=T.restore(await send(copy?'previous':'open',{id:row.id}));
     if(q.id!==row.id)throw Error('工程标识与文件不一致，原工程未修改');
     if(copy){
      q.name=q.name.slice(0,72)+'（上版恢复）';q.id=T.uid();
      await createCopy(q);inform('已从上次存档恢复独立副本，原文件未修改');return;
     }
     await send('remember',{id:q.id});loadProject(q,false,true);
    },true);
  const recovery=()=>{
   const row=arr.find(x=>x.id===$('[name=choose]:checked',popup)?.value);
   $('#recovery').innerHTML=row?.hasBackup?'<label class="check-export"><input type="checkbox" name="previous" '+(row.damaged?'checked disabled':'')+'> 恢复上一存档为独立副本，保留原文件</label>':row?.damaged?note('当前工程没有上一存档。可从外部备份恢复。'):'';
  };
  $('#dlg').onchange=e=>{if(e.target.name==='choose')recovery()};recovery();
 }
 async function createCopy(q){
  await save();
  hydrate(q);q.updated=new Date().toISOString();
  await send('save',{text:T.projectText(q),id:q.id});
  loadProject(q,false,true);
 }
 async function readProject(mode){
  await save();
  return fileChoice('.tcproj,.json,.bak',async(f,b)=>{
   const other=T.restore(IO.decode(b));hydrate(other);
   if(mode==='restore'){
    const q=T.copy(other);q.id=T.uid();q.name+='（恢复）';
    ask('恢复备份',q.name+'，共 '+q.lines.length+' 条管段。将另存为新的本地工程。','恢复',async()=>{await createCopy(q)});return;
   }
   if(mode==='merge'){
    const have=new Set(p.lines.map(T.identity));
    const uniqueLines=other.lines.filter(x=>!have.has(T.identity(x)));
    ask('合并管段材料表','从 '+other.name+' 合并 '+uniqueLines.length+' 条管段，跳过 '+(other.lines.length-uniqueLines.length)+' 条重复管段。仅合并录入底稿，按当前工程库重新匹配，附表和正式表调整不随之转入。','合并',()=>{
     change(()=>{for(const x of uniqueLines){
      const l=T.copy(x);l.id=T.uid();l.items.forEach(it=>it.id=T.uid());l.tag=p.order.map(k=>l[k]).filter(Boolean).join('-');p.lines.push(l);
     }});go('entry');
    });return;
   }
   ask('挂库','从 '+other.name+' 复制管件、壁厚、垫片、紧固件、物料、阀门和工况表，替换当前项目库。保留已有手填材料，建议先备份。','使用该库',()=>{
    change(()=>{for(const k of ['db','valves','media','conditions','catalog'])p[k]=T.copy(other[k])});go('grades')
   });
  });
 }
 let rawLines='',sourceFile='',pickVersion=0;
 function importTags(){
  const positions=Object.fromEntries([1,2,3,4,5].map(x=>[String(x),String(x)]));
  show('读入CAD管道号',`<div class="importhead">${F('path',sourceFile||'D:\\111','','readonly') }${B('pick-tags','选择源文件...') }${B('preview-tags','读入')}</div>
   <div class="mapping"><b>管道号排序</b>${T.order.map(k=>'<span>'+T.names[k]+'</span>').join('')}<span>位数</span>
   ${T.order.map(k=>sel('pos'+k,positions,String(p.order.indexOf(k)+1),'aria-label="'+T.names[k]+'位置"')).join('')}</div>
   <textarea name="source" id="tagfile" rows="6" placeholder="可直接粘贴管号，每行一条。也可使用制表符加上起点、终点。&#10;例如 CW-1001-200-L1B-H">${esc(rawLines)}</textarea>
   <div id="drawing-note"></div><div id="tag-preview"></div>${note('支持 111、TXT、CSV、文本 DXF 及本机 DWG 取号扩展。先预览核对，再确认导入。无效和重复管号跳过。')}
   `,'确认导入',()=>{
    const {data,order}=previewTags(),success=data.filter(x=>x.state==='ok'||x.state==='unknown');
    if(!success.length)throw Error('没有可新增的管段。请检查预览和位置顺序');
    if(p.lines.length&&order.join()!==p.order.join())throw Error('已有工程的字段顺序不能混用，请按原顺序整理或新建工程');
    if(p.lines.length+success.length>30000)throw Error('请拆分为少于 30,000 条管段的工程');
    change(()=>{p.order=order;const lines=T.insert(p,success);selected=lines[0].id;rowId=lines[0].items[0].id});
    rawLines='';sourceFile='';go('lines',p.lines.findIndex(l=>l.id===selected));inform('新增 '+success.length+' 条，已跳过 '+(data.length-success.length)+' 条');
   });
 }
 function previewTags(){
  const order=[];for(const k of T.order)order[Number(V('pos'+k,popup))-1]=k;
  rawLines=V('source',popup);const data=T.preview(p,rawLines,order);
  const count=state=>data.filter(x=>x.state===state).length;
  $('#tag-preview').innerHTML=note('可导入 '+count('ok')+'　未知等级 '+count('unknown')+'　重复 '+count('duplicate')+'　无效 '+count('invalid'))+
   '<div class="preview-list">'+data.slice(0,150).map(x=>`<div class="${x.state}"><span>${esc(x.tag||x.raw)}</span>　${esc(x.reason)}</div>`).join('')+'</div>';
  return {data,order};
 }
 function initEntry(){
  show('初始化管段材料表',note('初始化管段材料表在未统计材料前使用。默认只补齐缺少的类别。')+`<p class="redtext">重新初始化会清除已经录入的样表内容，请先备份。</p>
    ${lab('设备位号长度',F('tagLen',p.tagLength||'5'))}
    ${lab('排序方式',sel('orderBy',{seq:'管道序号',media:'物料名称'},sortKey))}
    <label><input type="checkbox" name="reset"> 重新初始化全部管段，清除现有底稿与正式表调整</label>`,'初始化',v=>{
    if(!p.lines.length)throw Error('请先读入管道号');
    if(!/^[1-9]\d?$/.test(v.tagLen))throw Error('位号长度为 1 至 99');
    change(()=>{
     p.tagLength=v.tagLen;sortKey=v.orderBy;
     for(const l of p.lines){
      if(v.reset)l.items=[];
      for(const entry of T.template(p))if(!l.items.some(x=>x.cat===entry.cat))l.items.push(entry);
      const guess=l.seq.slice(0,Number(v.tagLen));l.start||=guess;l.end||=guess;
     }
     if(v.reset){p.formal={};p.adjust={};p.manual=[]}
     sortLines();
    });go('entry');inform('初始化完成，请核对起点和终点');
   });
 }

 const fieldNames={dn:'公称直径',grade:'管道等级',name:'名称',spec:'技术规格',material:'材料',standard:'标准号',unit:'单位',qty:'数量',note:'备注',joints:'连接副数',gasket:'垫片厚度 mm',pn:'PN',strength:'等级或处理',weight:'单重',tag:'管号或设备位号',adjusted:'计入量'};
 function needRow(){
  const a=activeRec();if(!a)throw Error('请先读入管号或新增一条管段');return a;
 }
 function insertAt(l,it,pos){l.items.splice(Math.max(0,pos),0,it);rowId=it.id;selected=l.id}
 const seqCollator=new Intl.Collator('zh-CN',{numeric:true});
 function sortLines(){p.lines.sort((a,b)=>seqCollator.compare(a[sortKey],b[sortKey])||seqCollator.compare(a.seq,b.seq))}
 function itemDialog(){
  const {it,l}=needRow(),x=T.resolve(l,it,r.index),showFit=it.cat==='FFL',pipe=it.cat==='AGZ',mode=p.version>=2;
  const keys=['name','spec','qty','unit','dn','grade','pn','material','standard','note','weight',...(showFit?['joints','gasket']:[]),...(pipe&&mode?['thermal','insThickness','layers','shellDN']:[])];
  const controls={...fieldNames,thermal:'绝热材料覆盖',insThickness:'指定厚度 mm',layers:'绝热层数',shellDN:'伴热管壳 DN 覆盖'};
  const option=(k)=>k==='spec'&&pipe?lab('技术规格',F(k,it.spec,x.spec||'选择或手填','list="pipe-options"')+'<datalist id="pipe-options"></datalist>'):
    lab(controls[k],F(k,it[k],k==='joints'&&p.takeoff==='observed'?'自动按法兰数量':x[k]!=null&&k!=='qty'?'查表 '+x[k]:''));
  const extras=pipe&&mode?' <label><input type="checkbox" name="traced" '+(it.traced?'checked':'')+'> 伴热管壳按对应表选径，未命中时需明确填写管壳 DN</label>':'';
  const policy=showFit?(p.takeoff==='observed'?'副数留空时，按本行法兰数量与查表值试算。':'副数为空不计配套件。')+'明确填 0 不配套，非零手填副数优先。项目选用条件与单片计量需要复核。':'';
  show('编辑管段材料　'+l.tag,`<div class="fields">${lab('分类及排序号',sel('cat',Object.fromEntries(Object.entries(linecats).map(([k,v])=>[k,T.original(k)+' '+v])),it.cat))}
   ${keys.map(option).join('')}</div>
   ${showFit?'<label><input type="checkbox" name="verify" '+(it.fitChecked?'checked':'')+'> 已核实手填法兰仍适用该等级配套</label>'+note(policy):''}
   ${extras}<div id="selection-tips"></div>
   ${note('名称、规格和材料留空时按项目库匹配。行口径和等级留空时采用所属管段。切换类别后请复核单位和手填字段。')}`,'确定',v=>{
   if(v.dn&&!/^[1-9]\d{0,4}$/.test(v.dn))throw Error('请输入有效公称直径');
   if(v.weight&&!T.validLength(v.weight))throw Error('请填写非负单重');
   if(v.layers&&(!T.validCount(v.layers)||Number(v.layers)<1))throw Error('绝热层数应为正整数');
   if(v.insThickness&&(!T.validLength(v.insThickness)||!Number(v.insThickness)))throw Error('厚度须为正数');
   if(v.shellDN&&!/^[1-9]\d{0,4}$/.test(v.shellDN))throw Error('管壳 DN 须为正整数');
   change(()=>{
    for(const k of ['cat',...keys])it[k]=v[k].trim();it.fitChecked=!!v.verify;it.traced=!!v.traced;
    if(it.cat!=='FFL'){it.joints='';it.gasket='';it.fitChecked=false}
    if(it.cat!=='AGZ')it.traced=false;
    it.checkedKey=it.fitChecked?T.fitKey(l,it,r.index.grade(T.code(it.grade)||l.grade)):'';
   });
  },true);
  const refresh=()=>{
   const g=r.index.grade(T.code(V('grade',popup))||l.grade),dn=V('dn',popup)||l.dn;
   const opts=r.index.pipeOptions(g?.管子壁厚表,dn);
   const box=$('#selection-tips');let text='';
   if(!g)text=warnNote('查不到此等级，请在管件定义中新增该项目等级。');
   else if(pipe){
    $('#pipe-options').innerHTML=opts.map(o=>'<option value="'+esc(T.normalize(o.壁厚))+'">原行 '+esc(o.记录号)+'</option>').join('');
    text=note('管表　'+(g.管子壁厚表||'未指定')+'　DN'+dn+'　'+opts.length+' 个候选');
    if(opts.length>1)text+=warnNote('同口径有多个规格。按项目选定其中一项，或输入经确认的特殊规格。')+bar(...opts.map(o=>B('pick-spec',T.normalize(o.壁厚),pick(T.normalize(o.壁厚)))));
    if(mode&&$('[name=traced]',popup)?.checked){
     const maps=(p.db.tracing||[]).filter(q=>String(q.DN1)===dn);text+=note(maps.length===1?'原表对应管壳 DN '+maps[0].DN2+'。只调整管壳选径，面积仍按实际外径估算。':'伴热表没有唯一记录，请手填核定口径。');
    }
   }else if(showFit){
    const base=V('joints',popup)||(p.takeoff==='observed'?V('qty',popup):''),bolt=r.index.bolt(g.螺栓螺母表,dn);
    text=note('管件定义 #'+(g.记录号||'项目')+'　'+(g.法兰类型||g.法兰名称)+' '+(g.PN||'')+'　'+(g.螺栓螺母表||'未设置紧固件表'));
    if(base&&T.validCount(base))text+=note('查表参考，按 '+base+' 计　'+(g.垫片名称&&g.垫片名称!=='无'?g.垫片名称+' '+base+' 个。':'')+(bolt?bolt.螺栓名称+' '+Number(base)*Number(bolt.螺栓数量)+' 个，'+bolt.螺母名称+' '+Number(base)*Number(bolt.螺母数量)+' 个。':'紧固件未引用或未匹配。'));
   }
   box.innerHTML=text;
  };
  $('#dlg').oninput=refresh;refresh();
 }
 function newTag(tag=''){
  function submit(txt){
   const [item]=T.preview(p,txt);
   if(!item||item.state==='invalid'||item.state==='duplicate')throw Error(item?.reason||'管号为空');
   change(()=>{const [line]=T.insert(p,[item]);selected=line.id;rowId=line.items[0].id;selectedIndex=p.lines.length-1});scrollRow();
  }
  if(tag)return submit(tag);
  show('新增管段号',lab('管段编号',F('newLine','','CW-1001-200-L1B-H')),'新增',v=>submit(v.newLine));
 }
 function copyTag(){
  const src=p.lines.find(l=>l.tag===T.code(V('sourceTag'))),dst=p.lines.find(l=>l.tag===(T.code(V('destTag'))||current()?.tag));
  if(!src||!dst||src===dst)throw Error('请填写不同的来源管号与目标管号。可先用“提取管号”取当前行');
  ask('复制管号内容','将 '+src.tag+' 的材料复制到 '+dst.tag+'，保留目标管号、起终点和主管等级。已有材料行将被替换。','复制',()=>{
   change(()=>{dst.items=src.items.map(x=>({...x,id:T.uid(),fitChecked:false}));selected=dst.id;rowId=dst.items[0]?.id||''});inform('请复核行口径、数量与连接副数');
  })
 }
 function actEntry(a,id){
  const cur=activeRec(),l=cur?.l||current(),it=cur?.it;
  const moveTo=q=>{if(!q)throw Error('未找到记录');setRow(q.it.id);scrollRow()};
  const before=()=>Math.max(0,l.items.indexOf(it));
  switch(a){
   case 'item-detail':return itemDialog();
   case 'first':return moveTo(entry[0]);
   case 'last':return moveTo(entry.at(-1));
   case 'sort':sortKey=$('input[name="sort"]:checked').value;change(sortLines);return;
   case 'duplicate':needRow();change(()=>insertAt(l,{...it,id:T.uid()},before()+1));return;
   case 'copy':needRow();rowClip={...it};inform('已复制到内部剪贴板，请选目标行后粘贴');return;
   case 'paste':needRow();if(!rowClip)throw Error('请先点击“复制到...”');change(()=>insertAt(l,T.pasteItem(rowClip,l,it),before()));inform('沿用了目标行数量和 DN，请复核',true);return;
   case 'del-row':needRow();change(()=>{l.items.splice(before(),1);if(!l.items.length)l.items.push(T.item('EQT'));rowId=l.items[0].id});return;
   case 'blank-row':if(!l)throw Error('请先增加管段');change(()=>insertAt(l,T.item('EQT'),before()));return;
   case 'progress':return show('查询当前状态',note('总行数 '+entry.length+'，当前行 '+(activeIndex()+1)+'，数量已填 '+entry.filter(q=>T.trim(q.it.qty)).length+' 行。')+note('已录管段 '+p.lines.length+'，检查提示 '+r.issues.length+' 条。'));
   case 'rename-tag':if(!l)throw Error('尚无管号');change(()=>T.amend(p,l.id,V('tag')));return;
   case 'add-tag':return newTag(V('newTag'));
   case 'get-tag':needRow();$('[name="sourceTag"]').value=l.tag;inform('已提取当前管号，请选择目标行');return;
   case 'copy-tag':return copyTag();
   case 'clear-rows':{
    const lo=Number(V('lo')||1),hi=Number(V('hi')||entry.length);
    if(!Number.isInteger(lo)||!Number.isInteger(hi)||lo<1||hi>entry.length||lo>hi)throw Error('行号范围无效');
    const ids=new Set(entry.slice(lo-1,hi).map(x=>x.it.id));
    return ask('删除材料行','将删除第 '+lo+' 至 '+hi+' 行，管段编号仍保留。','删除',()=>change(()=>{for(const l of p.lines){l.items=l.items.filter(x=>!ids.has(x.id));if(!l.items.length)l.items=[T.item('EQT')]}}));
   }
   case 'find-tag':{
    const find=T.code(V('findtag'));if(!find)throw Error('请先填写要查找的管号');return moveTo(entry.find(q=>q.l.tag.includes(find)));
   }
   case 'find':{
    const lookup=['name','spec','dn','material','pn','note','cat','grade'].map(k=>[k,T.code(V('find'+k))]).filter(([,v])=>v);
    if(!lookup.length)throw Error('请先选择或填写查找条件');
    const start=activeIndex()+1;
    return moveTo([...entry.slice(start),...entry.slice(0,start)].find(q=>lookup.every(([k,v])=>T.code(sampleField(q,k)||q.x[k]).includes(v))));
   }
   case 'quick':{
    if(!l)throw Error('请先增加管段');
    const x=T.item(id),k=id==='FFL'?'pn':id==='AGZ'?'material':'spec';x.name=V(id+'n');x[k]=V(id+'s');
    change(()=>insertAt(l,x,before()));focusQty();return;
   }
   case 'insert-all':{
    const g=T.code(V('allgrade')),m=T.code(V('allmedia')),name=V('allname'),spec=V('allspec'),cat=V('allcat');
    if(!g&&!m)throw Error('至少选择管道等级或物料代号之一');
    if(!name)throw Error('请先填写名称');
    const match=p.lines.filter(x=>(!g||x.grade===g)&&(!m||x.media===m));
    if(!match.length)throw Error('没有符合条件的管段');
    return ask('全部插入','将向 '+match.length+' 个符合条件的管段各插入一行 '+name+'。','插入',()=>change(()=>match.forEach(x=>x.items.push({...T.item(cat),name,spec}))));
   }
   case 'replace':case 'rule':{
    const op=a==='rule'?T.rule(V('rule')):{from:V('from'),to:V('to')};
    const n=T.replaceItems(p,op);if(!n)throw Error('当前条件没有需要修改的行');
    return ask('核实替换','将修改 '+n+' 条材料。管号和排序号保留不变，请核实改后数据。','确定替换',()=>change(()=>T.replaceItems(p,op,true)));
   }
   case 'rule-help':{
    const s='REPLACE ALL 技术规格 WITH "D371X-10" FOR (ALLTRIM(物料名称)=="CWS" OR ALLTRIM(物料名称)=="CWR") AND ALLTRIM(排序号)=="BFM"';
    return show('高级替换示例',note('支持指定字段、带引号的值、ALLTRIM、等值比较、括号及 AND / OR 条件。仅对材料底稿执行字段替换，不执行输入的程序。')+'<textarea readonly rows="5">'+esc(s)+'</textarea>','填入示例',()=>{$('[name="rule"]').value=s});
   }
   default:throw Error('未支持的录入操作 '+a);
  }
 }
 function focusQty(){const f=$('tr.on input[data-field="qty"]');f?.focus();f?.select()}

 function recalc(k){
  if(k==='COAT'&&!p.paint.allPaint&&!p.paint.lines?.length)return show('初始化管道防腐表',note('请先在管道防腐设定选择适用的管段。'),'管道防腐设定',()=>go('paint'));
  const result=T.auxRows(p,k);
  const {rows,missing}=result;
  const txt='按本工程参数生成 '+rows.length+' 条，跳过或不完整 '+missing.length+' 项。更新时替换本类自动行，保留手工添加的行。';
  const body=note(txt)+note(k==='COAT'?(p.paint.rateUnit==='g'?'直管面积 × 单耗 × 层数 ÷ 1000。':'直管外表面积 × 总单耗。'):k==='EINS'?'优先使用核定值。否则按筒体几何量和手填封头面积估算。':p.version>=2?'管壳按长度进总表，面积体积在计算依据中。伴热只调整管壳选径。':'直管绝热体积取环形截面面积乘管长，保护层按外表面展开。')+note('不含管件、损耗及搭接。请按项目批准的计算表复核。')+
   (missing.length?'<div class="preview-list">'+missing.map(m=>'<p>'+esc(m)+'</p>').join('')+'</div>':'');
  return show('初始化'+titles[k],body,'生成',(rows.length||result.audit?.length||p.extra.some(x=>x.cat===k&&x.source))?()=>{change(()=>{T.refreshAux(p,k,result)});go(k)}:null);
 }
 function settingPageApply(){
  const form=$('[data-settings]'),data=new FormData(form),obj=Object.fromEntries(data);
  for(const [k,v] of Object.entries(obj)){
   if(/(?:[12]$|t3$|coat$|Rate$)/.test(k)&&v&&(!T.validLength(v)||Number(v)<=0))throw Error('尺寸及单耗须为正数');
  }
  if(tab==='paint'){
   obj.allPaint=data.has('allPaint');obj.lines=data.getAll('coatLine');delete obj.coatLine;
   if(p.version>=2){obj.skipInsulatedFinish=data.has('skipInsulatedFinish');if(obj.rateUnit==='g')for(const k of ['primer','finish'])if(obj[k]&&(!T.validCount(obj[k+'Layers'])||+obj[k+'Layers']<1||+obj[k+'Layers']>999))throw Error('按层计算需填写1至999的层数');}
  }
  if(tab==='thermal')for(const prefix of ['h','c']){
   if(obj[prefix+'name']&&!(Number(obj[prefix+'1'])>0&&Number(obj[prefix+'2'])>Number(obj[prefix+'1'])))throw Error('第二档上限应大于第一档，且均为正数');
  }
  change(()=>{p[tab]=obj});inform('已保存设定。需在对应初始化窗口生成用量。')
 }
 function factorPageApply(){
  const updates=p.factorDraft||{},positions=new Map(renderedRows.map((x,i)=>[x.factorKey,i]));
  for(const [key,v] of Object.entries(updates)){
   const index=positions.get(key);
   if(index===undefined)throw Error('暂存系数的材料已不在总表，请核实材料或放弃待应用项');
   if(!T.validFactor(v)){
    selectedIndex=index;recordPage=Math.floor(index/maxRows);render();
    const el=$('.regular tr.on input[data-fieldindex="2"]');
    el?.focus();el?.select();
    throw Error('第 '+(index+1)+' 行系数应在 1.000 至 1.100 之间，最多三位小数。全部待应用项均保留。');
   }
  }
  if(Object.keys(updates).length)change(()=>{Object.assign(p.factors,updates);delete p.factorDraft});
  go('total');
 }
 function showRecords(keys,values){
  return '<div class="preview-table"><table class="fox"><thead><tr>'+keys.map(x=>head(x)).join('')+'</tr></thead><tbody>'+values.map(r=>'<tr>'+r.map(x=>'<td>'+esc(x)+'</td>').join('')+'</tr>').join('')+'</tbody></table></div>';
 }
 const dataMeta=t=>({name:titles[t]||t,subtitle:p.name+' / '+p.no+(p.sample?' / 仅供演示':' / 核对稿')});
 function currentSheet(){
  if(Object.hasOwn(IO.outputNames,tab))return IO.materialSheet(p,r,tab);
  if(dbTabs.includes(tab)){
   const fields=T.fields[tab];return {...dataMeta(tab),header:fields,rows:renderedRows.map(row=>fields.map(k=>row[k]??''))};
  }
  return {...dataMeta(tab),header:columnsFor(tab),rows:renderedRows.map((x,i)=>dataCells(tab,x,i))};
 }
 const draftCheck=()=>'<label class="check-export"><input type="checkbox" name="allowDraft"> 已了解当前缺项，仅输出核对稿</label>';
 const draftRequired=s=>r.issues.some(x=>x.level==='error')&&(!s||Object.values(IO.outputNames).includes(s.name));
 function confirmDraft(s,v){
  if(draftRequired(s)&&!v.allowDraft)throw Error('当前有未解决的缺项。输出核对稿前请勾选确认。');
 }
 function previewReport(print){
  const s=currentSheet(),check=draftRequired(s);
  show('预览　'+s.name,note(s.subtitle)+(check?draftCheck():'')+showRecords(s.header,s.rows),'打印',v=>{confirmDraft(s,v);window.print();return false},true);
  if(print&&!check)window.print();
 }
 function exportCurrent(){
  const s=currentSheet();
  if(!draftRequired(s))return exportSheet(s);
  show('输出核对稿',note(s.name+'　'+s.rows.length+' 行。'+s.subtitle)+
   note('只输出当前有效行，待补及失效的自动计算行已排除。')+draftCheck(),'输出',v=>{confirmDraft(s,v);return exportSheet(s)});
 }
 function recordDialog(isNew,initial={}){
  const src=isNew?initial:collectRecord(),k=tab;
  if(k==='lines'){
   if(isNew)return newTag();
   return fieldDialog('编辑管道号',['tag','start','end'],src,data=>change(()=>{T.amend(p,src.id,data.tag);Object.assign(src,{start:data.start,end:data.end})}),{tag:'管段编号',start:'起点',end:'终点'});
  }
  if(k==='pairs')return go('lines',p.lines.findIndex(l=>l.media===src.media&&l.grade===src.grade));
  if(k==='issues')return locate(src);
  if(dbTabs.includes(k)){
   const fields=T.fields[k],arr=T.rows(p,k);
   const hints=Object.fromEntries(fields.map(key=>[key,unique(arr.map(x=>x[key]))]));
   hints.管子壁厚表=[...namesFor('pipes'),'无'];hints.螺栓螺母表=[...namesFor('bolts'),'无'];hints.管道等级=p.db.grades.map(x=>x.管道等级);
   return fieldDialog((isNew?'新增':'编辑')+T.labels[k],fields,{表名:selectedTable,...src},v=>{
    const key=T.keyFor(k,v);
    if(arr.some(q=>q!==src&&T.keyFor(k,q)===key))throw Error('相同主键已经存在，请修改已有行');
    change(()=>{
     const a=arr.indexOf(src);if(!isNew)arr.splice(a,1);
     T.mergeTable(p,k,[v]);const inserted=arr.pop();arr.splice(isNew?arr.length:a,0,inserted);
     if(publicTabs.includes(k))selectedTable=v.表名;
     selectedIndex=arr.filter(x=>!publicTabs.includes(k)||x.表名===selectedTable).indexOf(inserted);
     if(selectedIndex>=0)recordPage=Math.floor(selectedIndex/maxRows);
     filterText='';
    });
   },{},hints);
  }
  if(k==='equipment')return fieldDialog(titles[k],equipKeys,src,v=>change(()=>{
   if(!v.设备位号)throw Error('请输入设备位号');
   if(p.equipment.some(x=>x!==src&&T.code(x.设备位号)===T.code(v.设备位号)))throw Error('设备位号重复，请核对位号和台数');
   if(v.保护面积&&!T.validOutputQty(v.保护面积,'m²','EINS'))throw Error('保护面积应为非负数，最多四位小数');
   if(isNew)p.equipment.push(v);else Object.assign(src,v);
  }),{直径:'直径 mm',直筒高度:'直筒高度 mm',保温厚度:'保温厚度 mm',封头保温面积:'封头总面积 m²/台'});
  if(Object.hasOwn(extracats,k))return fieldDialog(titles[k],['tag','name','spec','material','qty','unit','standard','note'],src,v=>change(()=>{
   if(!v.name||!v.unit||!T.validOutputQty(v.qty,v.unit,k))throw Error('请填写名称、有效数量和单位。计件数量只能是整数');
   if(isNew)p.extra.push({...v,id:T.uid(),cat:k});else Object.assign(src,v);
  }),fieldNames);
  if(k==='features'){
   const l=p.lines.find(l=>l.tag===src.tag);
   return fieldDialog('编辑管道特性　'+src.tag,['start','end','ins',...columnsFor(k).slice(7)],src,v=>change(()=>{p.features[l.id]=v}),{start:'起点',end:'终点',ins:'保温代号'});
  }
  if(k==='parts'||k==='total'){
   const isTotal=k==='total';
   const keys=['name','spec','material','standard',isTotal&&!isNew?'adjusted':'qty','unit','dn','grade','pn','strength','weight','note'];
   if(isNew){
    const tags=Object.fromEntries(p.lines.map(l=>[l.id,l.tag]));
    if(!isTotal&&!p.lines.length)throw Error('请先增加管段');
    return show('插入空行',`<div class="fields">${lab('分类',sel('cat',linecats,'EQT'))}${isTotal?'':lab('管段编号',sel('lineId',tags,selected))}${keys.map(f=>lab(fieldNames[f],F(f,f==='unit'?'个':''))).join('')}</div>`,'插入',v=>{
     if(!v.name||!v.unit||!T.validOutputQty(v.qty,v.unit,v.cat))throw Error('请填写名称、数量和单位。件数只接受整数');
     change(()=>p.manual.push({...v,lineId:v.lineId||'',tag:tags[v.lineId]||'总表补项',id:T.uid()}));
    },true);
   }
   const manual=p.manual.find(t=>t.id===src.id);
   fieldDialog('编辑'+(isTotal?'总表计入量':'正式分材料'),keys,src,v=>{
    const amount=v[isTotal?'adjusted':'qty'];
    if(!v.name||!v.unit||!T.validOutputQty(amount,v.unit,src.cat))throw Error('请核对名称、单位和数量。计件须为整数，绝热和防腐量最多四位小数，其他连续量最多三位');
    if(v.weight&&!T.validLength(v.weight))throw Error('单重必须是非负数');
    change(()=>{
     if(isTotal){
      const clone={...v,base:src.qty,factor:src.factor};
      if(Number(v.adjusted)===src.adjusted&&!p.adjust[src.key]?.adjusted)delete clone.adjusted;
      p.adjust[src.key]=clone;
     }else{
      if(manual)Object.assign(manual,v);else T.editFormal(p,src,v);
     }
    });
   },fieldNames);
   if(!isTotal&&!manual){
    const grade=$('[name=grade]',popup);grade.readOnly=true;
    grade.title='取自底稿中的管道等级';
    $('#dlg-error').insertAdjacentHTML('beforebegin',note('管道等级来自录入底稿。更改等级请先关闭此窗口，点“查看来源”，在底稿修改并复核配套。'));
   }
  }
 }
 function locate(x){
  if(x.code==='FACTOR_PENDING')return go('factors');
  if(x.code==='EQUIPMENT_DUPLICATE'){go('equipment');filterText=x.tag;recordPage=0;return render()}
  if(!x.lineId&&x.code?.startsWith('LEGACY'))return go('archive');
  if(!x.lineId){const extra=p.extra.find(q=>q.id===x.id);return go(extra?.cat||(Object.hasOwn(extracats,x.cat)?x.cat:'total'))}
  selected=x.lineId;rowId=x.id||current()?.items[0]?.id||'';go('entry');scrollRow();
  if(x.id&&['JOINTS','FLANGE_OVERRIDE','FASTENER_MATERIAL','GASKET','SPEC','SPEC_DN','SPEC_PN','PIPE_SPEC_DN','NAME','PIPE_CHOICE','ITEM_GRADE'].includes(x.code))itemDialog();
 }
 function importTable(){
  const k=tab,isDB=dbTabs.includes(k),fields=isDB?T.fields[k]:k==='equipment'?equipKeys:['tag','name','spec','material','qty','unit','standard','note'];
  return fileChoice(isDB?'.csv,.dbf,.xlsx':k==='equipment'?'.xls,.xlsx,.csv':'.csv,.xlsx',async(f,bytes)=>{
   let data;
   if(k==='equipment'&&/\.xls$/i.test(f.name))data=IO.readEquipmentXls(bytes);
   else if(isDB&&!/\.xlsx$/i.test(f.name))data=IO.parseLibrary(f.name,bytes,k);
   else{
    const names=isDB?fields:columnsFor(k),headers=new Set([...names,...fields]);
    const match=row=>[names[0],fields[0]].includes(T.trim(row[0]))&&row.filter(x=>headers.has(T.trim(x))).length>=Math.min(2,fields.length);
    const raw=/\.xlsx$/i.test(f.name)?await IO.readXlsx(bytes,[titles[k],IO.outputNames[k]].filter(Boolean),match):IO.parseCSV(IO.decode(bytes));
    const i=raw.findIndex(match);
    if(i<0)throw Error('未找到表头，请先输出本表作为模板');
    const aliases=IO.headerIndices(raw[i],fields,names);
    if(k==='equipment'&&aliases.slice(0,10).some(n=>n<0))data=IO.equipmentFields(raw);
    else if(aliases.some((n,j)=>n<0&&(k!=='equipment'||j<10)))throw Error('表头不全，请用导出的列名');
    else data=raw.slice(i+1).filter(row=>row.some(x=>T.trim(x))).map(row=>Object.fromEntries(fields.map((key,j)=>[key,T.trim(row[aliases[j]])])));
   }
   if(!data.length)throw Error('没有可读的数据');
   if(data.some(row=>Object.values(row).some(x=>String(x??'').length>8192)))throw Error('字段超过 8192 字符，请缩短后导入');
   if(k==='equipment'){
    const have=new Set(p.equipment.map(x=>T.code(x.设备位号)).filter(Boolean));
    for(const eq of data){const id=T.code(eq.设备位号);if(!id||have.has(id))throw Error('设备位号为空或重复：'+id+'。未导入，请核实台数和已有记录');have.add(id)}
   }
   const counts=isDB?T.mergeTable(T.copy(p),k,data):{added:data.length,updated:0};
   ask('导入'+titles[k],'新增 '+counts.added+' 条，更新同键记录 '+counts.updated+' 条。仅改当前工程，是否继续？','导入',()=>change(()=>{
    if(isDB){T.mergeTable(p,k,data);if(publicTabs.includes(k))selectedTable=data[0].表名}
    else if(k==='equipment')p.equipment.push(...data);
    else p.extra.push(...data.map(x=>({...x,id:T.uid(),cat:k})));
    selectedIndex=0;recordPage=0;filterText='';
   }));
  });
 }

 function tableAction(a,id){
  const k=tab,isDB=dbTabs.includes(k),x=renderedRows[selectedIndex];
  const next=i=>{selectedIndex=Math.max(0,Math.min(renderedRows.length-1,i));recordPage=Math.floor(selectedIndex/maxRows);filterText='';render();scrollRow()};
  const arr=isDB?T.rows(p,k):k==='lines'?p.lines:k==='equipment'?p.equipment:p.extra;
  switch(a){
   case 'move':{
    if(!filteredRows)return next(({first:0,prev:selectedIndex-1,next:selectedIndex+1,last:renderedRows.length-1})[id]);
    if(!filteredRows.length)return;
    const pos=filteredRows.indexOf(selectedIndex);
    const target=({first:0,prev:Math.max(0,pos-1),next:Math.min(filteredRows.length-1,pos+1),last:filteredRows.length-1})[id];
    selectedIndex=filteredRows[target];recordPage=Math.floor(target/maxRows);render();scrollRow();return;
   }
   case 'part-find-tag':case 'part-find':{
    const cond=a==='part-find-tag'?[['tag',V('partTag')]]:['name','spec','material','note','cat','dn'].map(k=>[k,V('part-'+k)]).filter(q=>q[1]);
    if(!cond.length||!cond[0][1])throw Error('请输入查找条件');
    const n=renderedRows.length;
    for(let j=1;j<=n;j++){
     const i=(selectedIndex+j)%n;
     if(cond.every(([k,v])=>T.code(renderedRows[i][k]).includes(T.code(v)))){
      if(Math.floor(i/maxRows)===recordPage){selectGrid($('tr[data-index="'+i+'"]'));scrollRow()}
      else next(i);
      return;
     }
    }
    throw Error('没有找到匹配记录');
   }
   case 'part-example':return show('高级替换说明',note('仅更新当前正式分表，可按字段组合过滤。重新生成时可选择清除手填调整。')+note('REPLACE ALL 备注 WITH "待核" FOR ALLTRIM(排序号)=="BFM"'),'填入示例',()=>{$('[name=partRule]').value='REPLACE ALL 备注 WITH "待核" FOR ALLTRIM(排序号)=="BFM"'});
   case 'formal-rule':case 'formal-replace':{
    const rule=a==='formal-rule'?T.rule(V('partRule')):null,from=V('formalFrom'),to=V('formalTo');
    if(!rule&&!from)throw Error('请输入要替换的字符串');
    const ml=new Map(p.lines.map(l=>[l.id,l.media])),updates=[];
    for(const rec of renderedRows){
     const m={};
     if(rule){
      if(!rule.match({...rec,media:ml.get(rec.lineId)}))continue;
      if(rule.key==='grade')throw Error('请在管段底稿中修改等级后重新查表');
      m[rule.key]=rule.value;
     }else for(const f of ['name','material','spec','standard','note'])if(rec[f]?.includes(from))m[f]=rec[f].split(from).join(to);
     if(Object.keys(m).length)updates.push([rec,m]);
    }
    if(!updates.length)throw Error('未找到匹配的材料');
    return ask('替换正式分表','本次将修改 '+updates.length+' 行，底稿不变。请复核已有配套。','替换',()=>change(()=>{
     for(const [rec,m] of updates){
      const id=rec.id+':'+rec.cat,manual=p.manual.find(t=>t.id===rec.id);
      if(manual)Object.assign(manual,m);else p.formal[id]={...p.formal[id],...m};
     }
    }));
   }
   case 'filter':case 'reset-filter':filterText=a==='filter'?V('filter'):'';recordPage=0;render();return;
   case 'drop-record':{
    collectRecord();
    if(k==='parts'||k==='total'){
     return ask('剪切材料行',k==='total'?'该项计入量改为零，原值仍可追溯。':'该行将从正式表和总表中去掉，可通过撤销恢复。','确定',()=>change(()=>{
      clip={tab:k,data:T.copy(x)};
      if(k==='total')p.adjust[x.key]={...p.adjust[x.key],adjusted:'0',base:x.qty,factor:x.factor};
      else if(p.manual.some(m=>m.id===x.id))p.manual=p.manual.filter(m=>m.id!==x.id);
      else p.formal[x.id+':'+x.cat]={hide:true};
     }));
    }
    return ask('删除记录',k==='lines'?'将同时删除该管段的录入行。':'删除当前记录？可从辅助功能撤销。','删除',()=>change(()=>{
     const i=arr.indexOf(x);if(i<0)throw Error('未找到该记录');
     if(!isDB&&k!=='lines')clip={tab:k,data:T.copy(x)};
     arr.splice(i,1);selectedIndex=Math.max(0,selectedIndex-1);
     if(k==='lines'){p.manual=p.manual.filter(q=>q.lineId!==x.id);p.extra=p.extra.filter(q=>!x.items.some(it=>it.id===q.source))}
    }));
   }
   case 'copy-lib':case 'copy-extra':case 'copy-final':clip={tab:k,data:T.copy(collectRecord())};inform('已复制当前记录');return;
   case 'paste-lib':case 'paste-extra':case 'paste-final':{
    if(clip?.tab!==tab)throw Error('请先在本表复制记录');
    const v=T.copy(clip.data);
    if(isDB){const orig=collectRecord();return ask('粘贴','以复制内容更新当前行，保留管道等级 '+orig.管道等级+'。','粘贴',()=>change(()=>Object.assign(orig,v,{管道等级:orig.管道等级,记录号:'项目'})))}
    if(k==='total'||k==='parts'){
     const target=collectRecord();
     return change(()=>{const q={id:T.uid(),lineId:target.lineId||'',tag:target.tag||'总表补项',qty:String(v.qty)};
      for(const key of ['cat','name','material','standard','note','weight','strength','spec','unit','grade','dn','pn'])q[key]=v[key]||'';
      p.manual.push(q);
     });
    }
    if(k==='equipment')return recordDialog(true,{...v,设备位号:''});
    return change(()=>{v.id=T.uid();delete v.source;arr.splice(x?arr.indexOf(x):arr.length,0,v)});
   }
   case 'cut-tag':collectRecord();return change(()=>{clip={tab:'lines',data:T.copy(x)};p.lines.splice(p.lines.indexOf(x),1)});
   case 'paste-tag':{
    if(clip?.tab!=='lines')throw Error('请先剪切管段');
    if(p.lines.some(l=>l.tag===clip.data.tag))throw Error('该管段已存在');
    change(()=>{p.lines.splice(x?p.lines.indexOf(x):p.lines.length,0,T.copy(clip.data));clip=null});return;
   }
   case 'trace':{
    collectRecord();if(k==='parts'){selected=x.lineId;rowId=x.id;go('entry');scrollRow();return}
    show('汇总来源　'+x.name,showRecords(['管段编号','数量','单位','查表依据'],x.sources.map(t=>[t.tag,t.qty,x.unit,t.ref]))+note('合计 '+x.qty+'，系数 '+x.factor+'，计入量 '+x.adjusted+(x.changed?'（已调整）':'')));return;
   }
   case 'reset-record':collectRecord();return change(()=>{
    if(k==='total')delete p.adjust[x.key];else if(!p.manual.some(m=>m.id===x.id))delete p.formal[x.id+':'+x.cat];
    else throw Error('手工插入的记录没有原计算值');
   });
   case 'omit-bolts':return ask('分材料表显示','仅切换分表中的紧固件显示，保留总表及底稿。','确定',()=>change(()=>p.hideDetailedBolts=!p.hideDetailedBolts));
   case 'hide-zero':return change(()=>p.hideZeros=!p.hideZeros);
   case 'drop-nonpressure':return ask('删除非压力管道','仅从特性表隐藏压力管道代号为空的行。空白可能代表尚未填写，不能用此功能判定管道分类。','确定',()=>change(()=>{
    p.disabledTags=unique(p.disabledTags.concat(r.features.filter(f=>!f.压力管道代号).map(f=>f.id)));
   }));
   case 'all-features':return change(()=>p.disabledTags=[]);
   case 'init-features':return ask('初始化管道特性表','重新从管段与压力等级表读取数据，清除手工修改的特性表字段。','初始化',()=>change(()=>{p.features={};p.disabledTags=[]}));
   case 'tag-seq':case 'tag-media':sortKey=a==='tag-seq'?'seq':'media';change(sortLines);return;
   case 'clear-lib':case 'clear-extra':return ask('清空当前表','将清空本工程的“'+titles[k]+'”。建议先备份。','确定清空',()=>change(()=>{
    if(isDB||k==='equipment')arr.length=0;else {p.extra=p.extra.filter(q=>q.cat!==k);delete p.specTrace[k];if(p.auxSources)delete p.auxSources[k];if(p.auxAudit)delete p.auxAudit[k]}
   }));
   case 'make-table':{
    const n=V('newTable');if(!n||/^\d/.test(n)||namesFor(k).some(x=>T.code(x)===T.code(n)))throw Error('请填写不重复且不以数字开头的表名');
    change(()=>{(p.catalog[k]??=[]).push(n);selectedTable=n;filterText='';recordPage=0});return;
   }
   case 'mgr-tables':{
    if(!selectedTable)throw Error('请先建立或选择数据表');
    const count=p.db.grades.filter(g=>Object.values(g).includes(selectedTable)).length;
    return show('编辑已有表格',lab('当前表名',F('tableName',selectedTable))+note('当前有 '+count+' 个等级引用。改名时将同步更新引用。')+
     '<label><input type="checkbox" name="drop"> 删除此表及全部记录</label>','确定',v=>{
     const n=v.tableName.trim();if(!n||/^\d/.test(n))throw Error('表名格式无效');
     if(v.drop&&count)throw Error('尚有等级引用，请先修改引用');
     if(!v.drop&&n!==selectedTable&&namesFor(k).includes(n))throw Error('已有同名表');
     change(()=>{
      const orig=selectedTable;
      p.catalog[k]=(p.catalog[k]||[]).filter(q=>q!==orig);
      if(v.drop){p.db[k]=arr.filter(row=>row.表名!==orig);selectedTable=namesFor(k)[0]||''}
      else{
       p.catalog[k].push(n);arr.filter(q=>q.表名===orig).forEach(q=>q.表名=n);
       const key={pipes:'管子壁厚表',bolts:'螺栓螺母表',gaskets:'垫片名称'}[k];
       p.db.grades.filter(q=>q[key]===orig).forEach(q=>q[key]=n);selectedTable=n;
      }
     });
    });
   }
   case 'refresh':render();inform('已刷新');return;
   case 'add-record':return recordDialog(true);
   case 'edit-record':return recordDialog(false);
   case 'issue':return locate(collectRecord());
   case 'preview':case 'print':return previewReport(a==='print');
   case 'xls-current':return exportCurrent();
   case 'init':return initData(k);
   case 'import-extra':case 'import-db':return importTable();
   case 'recalc':return recalc(k);
   case 'apply-settings':return settingPageApply();
   case 'factor-apply':return factorPageApply();
   case 'factor-discard':return change(()=>{delete p.factorDraft});
   case 'reset-factors':return ask('初始化系数','取当前总表中的名称和材料，并将本工程的全部系数重置为 1。','初始化',()=>change(()=>{p.factors={};delete p.factorDraft}));
   default:throw Error('没有对应操作 '+a);
  }
 }
 function initData(k){
  const t=T.copy(p),count=T.initLibrary(t,k);
  show('初始化'+T.labels[k]+'表',note('从 '+p.lines.length+' 条管段提取 '+count+' 条新记录，保留已有项目数据。')+note('工况和材料参数需人工核实。'),'生成',()=>{change(()=>T.initLibrary(p,k));go(k)});
 }
 async function exportSheet(sheet){return download(p.name+'-'+sheet.name+'.xlsx',await IO.xlsx([sheet]))}
 function outputs(mode){
  const sheets=mode==='cad'?Object.keys(IO.outputNames).map(k=>IO.materialSheet(p,r,k)):IO.schedules(p,r);
  const fmt=mode==='cad'?'CAD':mode==='excel'?'XLSX':'CSV';
  const choice=mode==='excel'?{'all':'全套表格 · '+sheets.length+' 张'}:{};
  sheets.slice(0,mode==='cad'?6:sheets.length).forEach((s,i)=>choice['n'+i]=s.name+'（'+s.rows.length+' 行）');
  const issues=r.issues.filter(q=>q.level==='error').length;
  const body=lab('选择输出表格',sel('sheet',choice,mode==='excel'?'all':'n0'))+(mode==='cad'?lab('文件类型',sel('cadmode',{dxf:'可编辑 DXF 图纸',txt:'旧 CAD 接口 TXT · GBK（试配）'},'dxf')):'')+
   `<div id="outputDetail"></div>`+
   (r.held.length?warnNote('待补材料 '+r.held.length+' 行已隔离。分表、总表、CAD 不包括这些行，请查看待补清单。'):'')+
   (p.hideDetailedBolts?warnNote('分表当前隐藏紧固件，总表仍包含有效紧固件。'):'')+
   note('共 '+r.issues.length+' 项提示，其中 '+issues+' 项缺失或有误。所有导出仅作核对稿。')+
   (issues?draftCheck():'')+
   note(mode==='cad'?'DXF 为新绘制图框，旧式文本有 5 种固定列位。特性表末两列、旧版分页及图框均需在实际 CAD 中核对。':mode==='excel'?'全套包含数量状态、待补、法兰配套、附表试算及全部来源。':'带表头的 UTF-8 CSV，可用表格软件查看。');
  show('输出'+fmt+'格式',body,'输出',async v=>{
   const s=v.sheet==='all'?null:sheets[Number(v.sheet.slice(1))];
   confirmDraft(s,v);
   const label=p.name+'-'+(s?.name||'统材成果');
   if(mode==='excel')await download(label+'.xlsx',await IO.xlsx(s?[s]:sheets));
   if(mode==='cad'){
    const key=IO.mapName[s.name];
    if(v.cadmode==='txt'&&!key)throw Error('防腐表没有已验证的旧 TXT 接口，可以选择 DXF。');
    const sh=v.cadmode==='txt'?IO.exchange(p,r,key):IO.cadSheet(p,r,s.name);
    if(!sh.rows.length)throw Error('当前没有可输出的有效记录，绝热交换表请先刷新计算。');
    if(v.cadmode==='txt')await download(key+'.TXT',IO.legacyText(sh));else await download(label+'.dxf',IO.dxf(sh,p));
   }
   if(mode==='text')await download(label+'.csv',IO.csv(s));
  });
  const describe=()=>{
   const chosen=V('sheet',popup);const s=chosen==='all'?null:sheets[Number(chosen.slice(1))];
   let info=s?s.name+'　'+s.rows.length+' 行':p.name+'　'+editionLabel();
   if(mode==='cad'&&s){
    const key=IO.mapName[s.name],txt=V('cadmode',popup)==='txt';
    if(txt&&!key)info='此表仅有新绘制 DXF 输出。';
    else{
     const sh=txt?IO.exchange(p,r,key):IO.cadSheet(p,r,s.name);
     info=(txt?key+'.TXT':'DXF')+'　'+sh.header.length+' 列　'+sh.rows.length+' 行';
     if(sh.first)info+='　预计 '+(sh.rows.length?IO.layoutPlan(sh).length:0)+' 页';
     if(key==='GDGRCL'||key==='SBGRCL')info+='。隔热交换表取最近的计算记录，不代替手工材料附表。';
    }
   }
   $('#outputDetail').textContent=info;
  };
  const explain=()=>{try{describe()}catch(err){$('#outputDetail').textContent=err.message}};
  $('#dlg').onchange=explain;explain();
 }
 async function command(k){
  openDrop(-1);
  if(titles[k])return go(k);
  if(k==='editions')return editionsDialog();
  if(k==='legacy')return legacyDialog();
  if(k==='track'){
   if(['archive','pending','fits','parts','lines','features'].includes(tab)){
    const x=renderedRows[selectedIndex],l=p.lines.find(l=>l.tag===x?.tag||l.id===x?.lineId);
    if(l)return tracePanel(l);
   }
   return tracePanel();
  }
  if(k==='policies')return settingsDialog();
  if(k==='lib-report')return libReport();
  if(k.startsWith('init-'))return k==='init-entry'?initEntry():initData(k.slice(5));
  if(k.startsWith('gen-')){
   const group=k.slice(4);if(['PINS','EINS','COAT'].includes(group))return recalc(group);
   const parts=group==='parts';
   return show(parts?'生成分材料表':'生成总材料表',note('当前工程有 '+p.lines.length+' 个管段，'+r.usable.length+' 行计入，'+r.held.length+' 行待补，'+r.issues.length+' 项待核。')+
     (parts?lab('排序方式',sel('sequence',{seq:'管段序号',media:'物料名称'},sortKey)):'')+
     note('材料表随底稿更新，已有正式表调整默认保留。')+'<label><input type="checkbox" name="reset"> 清除本表手工调整并重新生成</label>','生成',v=>{
      change(()=>{if(parts){sortKey=v.sequence;sortLines();if(v.reset){p.formal={};p.hideDetailedBolts=false}}
       else if(v.reset){p.adjust={};p.hideZeros=false}});
      go(group);
     });
  }
  switch(k){
   case 'new':case 'saveas':case 'meta':return projectDialog(k);
   case 'open':return openProjects();
   case 'demo':await save();loadProject(T.demoV2());return;
   case 'save':if(!dirty&&!persisted)changed();await save();lastSave='已保存 '+new Date().toTimeString().slice(0,5);updateLabel();inform('已保存当前工程');return;
   case 'restore':case 'merge':case 'attach':return readProject(k);
   case 'backup':return download(p.name+'-工程备份.tcproj',T.projectText(p));
   case 'import':return importTags();
   case 'cad':case 'excel':case 'text':return outputs(k);
   case 'exit':await save();if(api)return send('exit');return go('home');
   case 'undo':case 'redo':return revert(k==='redo');
   case 'help':return show('材料统计软件　使用说明',
    '<h3>统材助手 '+T.version+'　快速使用</h3>'+note('文件 → 新建工程。连接CAD管道号 → 读入CAD管道号，可粘贴或选择 111、TXT、CSV、文本 DXF。')+
    note('先核实物料、管件、阀门及压力等级，再初始化样表。点击数量格直接输入，回车跳到下一行，双击行可编辑配套和标准。空白表示未确认，填 0 表示不需要。')+
    note((T.isPublicDemo?'新建工程默认使用空白自建库和手填连接副数。示例数据仅供教学。':'安装库新工程按法兰栏试算，手填连接副数优先。试算证据只有两条 L1B DN25。')+' 配套口径可在总材料汇总菜单切换。')+
    note('分表和总表可双击调整。计入量按名称和材料设置系数，件数向上取整，2.x 工程的绝热和防腐量保留四位小数，其他连续量保留三位。保温防腐按直管或筒体几何量估算，需按批准的设计文件复核。')+
    note('Ctrl+S 保存，Ctrl+F 查找管段或材料，Ctrl+逗号打开设置。工程自动保存于本机。辅助功能可备份为 .tcproj，打开工程时可从上一存档恢复副本。')+
    note('可从文件菜单导入原版 DBF，选定单一阶段另建工程。底部有逐管追溯、项目库、待补与数据检查。请先核对两版等级差异和旧表漏项，所有成果均为核对稿。'));
   default:throw Error('未知菜单 '+k);
  }
 }
 async function act(el){
  const {a,id,k}=el.dataset;
  if(a==='menu')return openDrop(Number(id));
  if(a==='cmd'){
   await command(id);
   if(popup.open&&proof[id]&&id!=='help')$('#dialog-title').insertAdjacentHTML('beforeend',evidenceTag(id,1));
   return;
  }
  if(a==='dismiss')return popup.close();if(a==='evidence')return evidenceTable();
  if(a==='end')return go('home');
  if(a==='min'){mini=!mini;$('.child').classList.toggle('mini',mini);return}
  if(a==='zoom'){if(mini)mini=false;else zoom=!zoom;$('.child').classList.remove('mini');$('.child').classList.toggle('zoom',zoom);return}
  if(a==='page'){
   if(k==='entry'){
    const item=entry[(page+Number(id))*maxRows];
    if(item)setRow(item.it.id);
    return;
   }
   recordPage+=Number(id);render();return;
  }
  if(a==='undo'||a==='redo')return revert(a==='redo');
  if(a==='pick-spec'){$('[name=spec]',popup).value=id;return}
  if(a==='pick-library'||a==='pick-dbf')return selectOld(id==='folder',a==='pick-library');
  if(a==='open-traced')return entryLocate('',id);
  if(['only-diff','archive-info','audit-trace','audit-locate','aux-audit','accept-ref','restore-fit'].includes(a))return auditAction(a,id);
  if(a==='pick-tags')return fileChoice('',async(f,b)=>{
   const seq=++pickVersion,target=$('#tagfile');if(!target)return;
   const warn=$('#drawing-note'),isDrawing=/\.dwg$/i.test(f.name)||String.fromCharCode(...new Uint8Array(b,0,Math.min(b.byteLength,4)))==='AC10';
   let raw,warning='';
   if(isDrawing){
    if(!api)throw Error('DWG 取号需要桌面版及本机读取扩展。也可导入文本 DXF。');
    warn.innerHTML=note('正在本机读取图纸文字，请稍候…');target.value='';sourceFile='';rawLines='';
    try{
     const info=JSON.parse(await send('readDwg',{data:base64(new Uint8Array(b))}));
     if(!popup.open||$('#tagfile')!==target||seq!==pickVersion)return;
     raw=info.tags.join('\n');warning=info.header+'　'+info.entities+' 个实体，'+info.tags.length+' 条候选文字。'+(info.warnings.length?'读取警告 '+info.warnings.join('、')+'，可能漏读。':'')+'请与图纸核对，无外参取号和长度测量。';
    }catch(err){warn.innerHTML=warnNote(err.message);return}
   }else{
    const txt=IO.decode(b);raw=/\.dxf$/i.test(f.name)?T.dxfTags(txt).join('\n'):txt;
   }
   if(!popup.open||$('#tagfile')!==target||seq!==pickVersion)return;
   warn.innerHTML=warning?warnNote(warning):'';sourceFile=f.name;rawLines=raw;
   target.value=rawLines;$('[name="path"]',popup).value=f.name;previewTags();
  });
  if(a==='preview-tags'){
   if(!V('source',popup)&&api&&!sourceFile){
    const b=await send('defaultTags');
    if(b)$('#tagfile').value=IO.decode(Uint8Array.from(atob(b),ch=>ch.charCodeAt(0)));
   }
   return previewTags();
  }
  if(tab==='entry')return actEntry(a,id);
  return tableAction(a,id);
 }
 function selectGrid(tr){
  if(!tr)return;
  if(tr.dataset.r){if(tr.dataset.r!==rowId)setRow(tr.dataset.r);return}
  if(tr.dataset.index===undefined)return;
  const i=Number(tr.dataset.index);if(selectedIndex===i)return;
  selectedIndex=i;
  $$('.regular tr.on').forEach(row=>row.classList.remove('on'));tr.classList.add('on');
  if($('#lib-form'))$('#lib-form').innerHTML=libForm();
 }
 function markEquipment(){
  const conflicts=T.duplicateEquipment(p.equipment);
  for(const cell of $$('.regular tr[data-index] [data-fieldindex="0"]')){
   const conflict=conflicts.has(T.code(cell.value));
   cell.classList.toggle('badvalue',conflict);cell.title=conflict?'设备位号重复，本位号自动量已暂停':'';
  }
 }
 function refreshNumbers(){
  report();
  const s=$('.status');if(s)s.outerHTML=statusbar();
  if(tab==='entry'){entryReport=null;updateMarkers()}
  if(tab==='equipment')markEquipment();
 }
 function track(target){
  if(!target.dataset.hasEdit){snapshot();target.dataset.hasEdit='1'}
  changed();
 }
 function inlineEdit(el){
  const tr=el.closest('tr'),col=el.dataset.field, i=Number(el.dataset.fieldindex);
  if(tr?.dataset.r&&col){
   const q=entryById.get(tr.dataset.r);if(!q)return;
   track(el);q.it[col]=el.value;q.x=T.resolve(q.l,q.it,r.index);
   if(['name','spec','material','pn','grade','dn','standard'].includes(col))q.it.fitChecked=false;
   const sum=$('[data-col="sum"]',tr);if(sum)sum.textContent=q.it.weight&&q.it.qty&&T.validLength(q.it.weight)&&T.validLength(q.it.qty)?String(Number((Number(q.it.weight)*Number(q.it.qty)).toFixed(3))):'';
   el.classList.toggle('badvalue',col==='qty'&&el.value!==''&&!T.validLength(el.value));
   return;
  }
  if(el.dataset.end){const l=current();if(l){track(el);l[el.dataset.end]=el.value}return}
  if(!tr||Number.isNaN(i))return;
  const x=renderedRows[Number(tr.dataset.index)];if(!x)return;
  if(tab==='factors'&&i===2){
   track(el);const value=el.value.trim(),edits=p.factorDraft??={};
   if(T.validFactor(value)&&Number(value)===x.factor)delete edits[x.factorKey];else edits[x.factorKey]=value;
   el.classList.toggle('badvalue',!T.validFactor(value));
   $('#factor-info').textContent=factorCount();return;
  }
  if(tab==='equipment'){track(el);x[equipKeys[i]]=el.value}
  else if(Object.hasOwn(extracats,tab)){track(el);x[['tag','name','spec','material','qty','unit','standard','note'][i]]=el.value}
  else if(tab==='lines'&&i>=7){track(el);x[i===7?'start':'end']=el.value}
 }
 function finishField(el){
  if(el.dataset.hasEdit){delete el.dataset.hasEdit;refreshNumbers();return}
  const tr=el.closest('tr'),i=Number(el.dataset.fieldindex),v=el.value.trim();
  if(tab==='lines'&&tr&&i===1){
   const l=renderedRows[Number(tr.dataset.index)];
   if(v!==l.tag){
    try{T.amend(T.copy(p),l.id,v);snapshot();T.amend(p,l.id,v);changed();refreshNumbers();
     [l.tag,l.media,l.seq,l.dn,l.grade,l.ins].forEach((s,k)=>{if(k===0)el.value=s;else tr.cells[k+2].textContent=s})}
    catch(err){el.value=l.tag;throw err}
   }
   return;
  }
  if(!dbTabs.includes(tab))return;
  const isForm=el.name?.startsWith('lib-');if(!isForm&&!tr)return;
  const keys=T.fields[tab].filter(f=>!publicTabs.includes(tab)||f!=='表名');
  const key=isForm?el.name.slice(4):keys[i],idx=isForm?selectedIndex:Number(tr.dataset.index);
  const obj=renderedRows[idx];if(!obj||!key||v===(obj[key]||''))return;
  const updated={...obj,[key]:v};const group=T.rows(p,tab);
  if(T.keyNames(tab).some(k=>!T.trim(updated[k]))||group.some(o=>o!==obj&&T.keyFor(tab,o)===T.keyFor(tab,updated))||
     (key==='DN'&&!/^[1-9]\d{0,4}$/.test(v))){el.value=obj[key]||'';throw Error('主键为空、重复或 DN 格式无效')}
  snapshot();obj[key]=v;obj.记录号='项目';changed();refreshNumbers();
  const linked=$('tr[data-index="'+idx+'"] input[data-fieldindex="'+keys.indexOf(key)+'"]');if(linked)linked.value=v;
  const form=$('[name="lib-'+key+'"]');if(form&&idx===selectedIndex)form.value=v;
 }
 document.addEventListener('click',e=>{
  const b=e.target.closest('[data-a]');if(!e.target.closest('.menu')&&openMenu!==-1)openDrop(-1);
  const top=e.target.closest('[data-head]');
  if(top){
   const key=top.dataset.head;
   if(key==='settings')settings.open();
   else if(key==='find-next')findFast(false);
   else if(key==='fold'){
    folded=!folded;
    $('.entry-layout').classList.toggle('tools-collapsed',folded);
    top.setAttribute('aria-pressed',String(folded));$('span',top).textContent=folded?'展开工具':'收起工具';
    scrollRow();
   }else command(key).catch(failure);
   return;
  }
  if(b)act(b).catch(failure);
  else if(!popup.open)selectGrid(e.target.closest('tr'));
 });
 document.addEventListener('mouseover',e=>{
  const top=e.target.closest('.topMenu');if(top&&openMenu!==-1&&openMenu!==Number(top.dataset.id))openDrop(Number(top.dataset.id),true);
 });
 document.addEventListener('dblclick',e=>{
  if(popup.open)return;
  if(e.target.closest('.winbar')&&!e.target.closest('button')){act({dataset:{a:'zoom'}}).catch(failure);return}
  const row=e.target.closest('tr');if(!row||e.target.matches('input'))return;
  try{selectGrid(row);if(row.dataset.r)itemDialog();else if(row.dataset.index&&['archive','pending','fits'].includes(tab))locateAudit(true);else if(row.dataset.index&&tab!=='factors')recordDialog(false)}catch(err){failure(err)}
 });
 document.addEventListener('focusin',e=>{
  if(popup.open)return;selectGrid(e.target.closest('tr'));
  if(e.target.matches('td input'))e.target.select();
 });
 document.addEventListener('input',e=>{if(!popup.open&&e.target.matches('input'))inlineEdit(e.target)});
 document.addEventListener('change',e=>{
  if(popup.open)return;
  try{
   if(e.target.name==='checkFilter'){kind=e.target.value;filterText='';recordPage=0;selectedIndex=0;render();return}
   if(e.target.name==='table'){selectedTable=e.target.value;filterText='';recordPage=0;selectedIndex=0;render();return}
   if(e.target.name==='sort')sortKey=e.target.value;
   if(e.target.matches('input'))finishField(e.target);
  }catch(err){failure(err)}
 });
 document.addEventListener('keydown',e=>{
  try{
   if(e.isComposing)return;
   if(e.ctrlKey&&e.key===','&&!popup.open){
    e.preventDefault();if(settings.activePage())settings.close();else{openDrop(-1);settings.open()}return;
   }
   if(settings.activePage())return;
   if(!popup.open&&tab==='entry'&&e.ctrlKey&&e.key.toLowerCase()==='f'){
    e.preventDefault();const f=$('#quick-query');f.focus();f.select();return;
   }
   if(!popup.open&&e.target.id==='quick-query'){
    if(e.key==='Enter'){e.preventDefault();findFast(e.shiftKey)}
    if(e.key==='Escape'){e.target.value='';focusQty()}
    return;
   }
   if(e.key==='Escape'&&openMenu!==-1){openDrop(-1);return}
   if(popup.open)return;
   const key=e.key.toLowerCase();
   if(e.ctrlKey&&key==='s'){e.preventDefault();document.activeElement?.blur();command('save').catch(failure);return}
   if(e.ctrlKey&&['z','y'].includes(key)&&!e.target.matches('input,textarea')){e.preventDefault();revert(key==='y');return}
   if(e.key==='Enter'&&e.target.name==='filter'){e.preventDefault();tableAction('filter');return}
   if(e.target.matches('.topMenu')&&['ArrowLeft','ArrowRight','ArrowDown'].includes(e.key)){
    e.preventDefault();let idx=Number(e.target.dataset.id);
    if(e.key==='ArrowDown'){openDrop(idx,true);$('.drop:not([hidden]) button')?.focus()}
    else{$$('.topMenu')[(idx+(e.key==='ArrowLeft'?-1:1)+menus.length)%menus.length].focus()}
    return;
   }
   if(e.target.closest('.drop')&&['ArrowUp','ArrowDown'].includes(e.key)){
    const b=$$('button',e.target.closest('.drop'));b[(b.indexOf(e.target)+(e.key==='ArrowUp'?-1:1)+b.length)%b.length].focus();e.preventDefault();return;
   }
   if(e.target.matches('td input')&&['Enter','ArrowDown','ArrowUp'].includes(e.key)){
    e.preventDefault();const t=e.target,k=t.dataset.field,field=t.dataset.fieldindex;
    const steps=$$(k?'td input[data-field="'+k+'"]':'td input[data-fieldindex="'+field+'"]');
    const step=e.key==='ArrowUp'||e.shiftKey?-1:1;
    const next=steps[steps.indexOf(t)+step];
    if(next){next.focus();next.select()}
    else if(k&&page+step>=0&&(page+step)*maxRows<entry.length){
     t.blur();
     let pos=step===1?(page+1)*maxRows:page*maxRows-1;
     if(k==='joints'||k==='gasket')while(entry[pos]&&entry[pos].it.cat!=='FFL')pos+=step;
     if(entry[pos]){
      setRow(entry[pos].it.id);scrollRow();
      $('tr.on [data-field="'+k+'"]')?.focus();
     }
    }else t.blur();
   }
  }catch(err){failure(err)}
 });
 /* PROJECT_UI */
 async function boot(){
  let saved;
  await settings.init();
  try{saved=await send('load');const loaded=!!saved&&saved!=='null';loadProject(loaded?T.restore(saved):T.demoV2(),false,loaded)}
  catch(err){loadProject(T.demoV2());inform('工程读取失败，当前显示示例。请用“文件 → 打开工程”检查上一存档。'+err.message,true)}
  window.tcReady=true;
  settings.begin();
 }
 boot();
})();
