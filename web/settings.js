'use strict';
// Settings are independent of project files and their undo history.
function createSettings({api,send,save,inform,esc,engine}){
 const root=document.getElementById('preferences'),work=document.getElementById('app');
 const get=s=>root.querySelector(s);
 const shapes={
  arrow:'M19 12H5m6-6-6 6 6 6',right:'m9 6 6 6-6 6',external:'M5 9v10h10M9 5h10v10M19 5 8 16',
  gear:'M9 5 10 2h4l1 3 2 1 3-.5 2 3.5-2 2v2l2 2-2 3.5-3-.5-2 1-1 3h-4l-1-3-2-1-3 .5-2-3.5 2-2v-2l-2-2L4 5.5 7 6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0',
  save:'M4 3h12l5 5v13H3V3Zm3 0v6h9V3M7 21v-8h10v8',
  download:'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
  folder:'M2.5 6h7l2-2H21v14H3ZM3 9h18',
  search:'M16 16l5 5M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0',
  about:'M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0M12 11v6m0-10v.5',
  general:'M4 7h3m4 0h9M4 17h9m4 0h3M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
  log:'M6 3h13v18H5V3h1ZM9 8h6m-6 4h6m-6 4h4',
  check:'M20 9a8 8 0 1 0 .1 6M20 4v5h-5',
  memory:'M5 5h14v14H5ZM9 9h6v6H9ZM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3',
  community:'M4 4h16v12h-9l-5 4v-4H3V4h1ZM7 8h9m-9 4h6',
  feedback:'M12 3 2 20h20ZM12 9v4m0 3v.3',
  source:'m8 6-6 6 6 6m8-12 6 6-6 6M14 3l-4 18',
  uninstall:'M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15m-8 4v7m4-7v7',
  tools:'M3 4h18v16H3ZM3 14h18M8 17h8',
  home:'M3 11 12 3l9 8M6 10v11h12V10M10 21v-7h4v7',
  plus:'M12 5v14M5 12h14',close:'m6 6 12 12m0-12L6 18'
 };
 const svg=(key,size=16)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="${shapes[key]||''}"/></svg>`;
 const mark=`<svg class="tc-mark" aria-hidden="true" viewBox="0 0 40 40"><rect x="1" y="1" width="38" height="38" rx="10" fill="#11675f"/><path d="M9 13h22M20 14v16" stroke="#eef8f6" stroke-width="5"/><path d="M10 9v8m20-8v8m-14 12h8" stroke="#ffd074" stroke-width="2.5"/></svg>`;
 const defaults={appearance:'modern',density:'comfortable',autoUpdate:false,startup:false,lastCheck:''};
 let prefs={...defaults},version=engine.version+'.0',installed=false,warning='',active='about',returnTo=null,memTimer=0,autoTimer=0;
 let busy='',notice='',failed=false,ready=false,release=null,fromAutomatic=false,updateSeq=0,prefBusy=false,testing=false;
 let requested=false;
 function apply(){
  const el=document.documentElement;
  el.dataset.appearance=prefs.appearance==='classic'?'classic':'modern';
  el.dataset.density=prefs.density==='compact'?'compact':'comfortable';
 }
 const date=s=>{const d=new Date(s);return s&&!Number.isNaN(d.valueOf())?d.toLocaleString('zh-CN',{hour12:false,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'}):''};
 const activePage=()=>!root.hidden;
 async function init(){
  if(api){
   try{
    const config=await send('config');prefs={...defaults,...config.prefs};installed=!!config.installed;version=config.version||version;warning=config.warning||'';testing=!!config.test;
    if(config.catalog){
     const data=JSON.parse(config.catalog);
     if(typeof engine.useCatalog!=='function')throw Error('本机库接口不可用');
     engine.useCatalog(data);
    }
   }catch(e){warning='未能载入本机设置或自有库。请核对项目等级。'+e.message}
  }else{
   try{const local=JSON.parse(localStorage.getItem('tc.appearance')||'{}');prefs.appearance=local.appearance||'modern';prefs.density=local.density||'comfortable'}catch{}
  }
  apply();
 }
 function header(doc){
  const button=(act,label,icon,title='')=>`<button type="button" data-head="${act}" title="${esc(title||label)}">${svg(icon)}<span>${label}</span></button>`;
  return `<header class="workspace-top">
   <div class="workspace-id">${mark}<strong>统材助手</strong></div>
   <button type="button" data-head="open" class="project-jump" title="切换工程">${svg('folder')}<span>${esc(doc.name)}</span>${doc.sample?'<small>演示</small>':''}${svg('right',14)}</button>
   <div class="grow"></div><div class="head-actions">
    ${button('save','保存','save','保存工程  Ctrl+S')}${button('excel','导出','download','导出工作簿')}
    <button data-head="settings" id="tc-settings-button" type="button" title="设置  Ctrl+," aria-label="设置">${svg('gear',17)}<span>设置</span><i class="update-dot" ${ready||release?.available?'':'hidden'}></i></button>
   </div></header>`;
 }
 const button=(key,label,icon,css='')=>`<button class="pref-btn ${css}" type="button" data-pref="${key}">${icon?svg(icon):''}${label}</button>`;
 const external=(key,title)=>`<button class="pref-link" type="button" data-link="${key}">${svg(key)}<span>${title}</span>${svg('external',14)}</button>`;
 const switchRow=(key,label,help)=>`<div class="pref-row"><div><strong>${label}</strong><p id="info-${key}">${help}</p></div>
   <button type="button" class="pref-switch" data-option="${key}" role="switch" aria-label="${label}" aria-describedby="info-${key}" aria-checked="${!!prefs[key]}" ${api?'':'disabled'}><span></span></button></div>`;
 const choices=(key,label,desc,values)=>`<div class="pref-row"><div><strong>${label}</strong><p>${desc}</p></div><div class="pref-choice" role="group" aria-label="${label}">${Object.entries(values).map(([k,v])=>`<button type="button" aria-pressed="${prefs[key]===k}" data-option="${key}" data-value="${k}">${v}</button>`).join('')}</div></div>`;
 const auto=()=>switchRow('autoUpdate','自动更新','开启后每天在应用内检查一次。新版校验通过后，保存工程并正常退出时安装。');
 const changelog=()=>`<article class="release-block"><h3>版本 ${esc(version)} <small>当前安装</small></h3><ul>${(window.TC_CHANGES||[]).map(x=>`<li>${esc(x)}</li>`).join('')}</ul></article>`;
 function updateStatus(){
  document.querySelectorAll('.update-dot').forEach(x=>x.hidden=!ready&&!release?.available);
  if(!activePage())return;
  const el=get('#release-state');if(!el)return;
  const check=get('[data-pref=check]');if(check){check.disabled=!!busy||ready||!api;check.innerHTML=svg('check')+(busy==='check'?'检查中…':'检查更新');}
  const when=date(prefs.lastCheck);
  const text=notice||(when?'上次检查　'+when:'尚未检查更新');
  const info=release?.available&&!ready&&!busy;
  el.className='release-state'+(failed?' is-error':ready?' is-ready':'');
  el.innerHTML=`<div aria-live="polite">${esc(text)}</div>`+
   (busy?button('cancel-update','取消',null,'plain'):ready?button('install','保存并退出安装',null,'primary')+button('cancel-update','暂不安装',null,'plain'):
    info&&release.canInstall&&installed?button('download','下载并校验','download','primary'):'')+
   (info||failed?button('releases','打开发布页','external','plain'):'');
  const preview=get('#new-release');
  if(preview){
   preview.hidden=!release?.available;
   preview.innerHTML=release?.available?`<h3>新版 ${esc(release.version)}</h3><div class="pref-notes">${esc((release.notes||'可在发布页查看更新内容。').slice(0,4000))}</div>`:'';
  }
 }
 function about(){
  return `<section class="pref-group"><div class="version-top">${mark}<div><h2>统材助手</h2><p>版本 <b id="app-version">${esc(version)}</b>　·　Windows x64</p></div>
   <div class="grow"></div>${button('log','更新内容','log','plain') + button('check','检查更新','check','primary')}</div>
   <div id="release-state" class="release-state"></div>
   <div id="new-release" hidden></div>${auto()}</section>
   <h3 class="pref-section-title">运行状态</h3><section class="pref-group">
   <div class="pref-row memory-row">${svg('memory',22)}<div><strong>内存占用</strong><p id="memory-detail">正在读取工作集…</p></div><div class="grow"></div><strong id="memory-total">—</strong>${button('memory','刷新', 'check','plain')}</div></section>
   <h3 class="pref-section-title">社区与支持</h3>
   <div class="pref-group pref-links">${external('community','社区讨论')+external('feedback','反馈问题')+external('source','开源仓库')}</div>
   <div class="pref-foot"><p>工程保存在本机。反馈时请先删除图号、客户资料和项目数据。</p>${button('uninstall','卸载统材助手','uninstall','danger')}</div>
   <div id="remove-confirm" class="remove-confirm" hidden></div>`;
 }
 function general(){
  return `<h3 class="pref-section-title first">启动与更新</h3><section class="pref-group">
   ${switchRow('startup','开机自启','登录 Windows 后最小化启动，仅对当前用户生效。')+auto()}
   </section><h3 class="pref-section-title">工作区</h3><section class="pref-group">
   ${choices('appearance','界面风格','保留工程和当前录入位置。',{modern:'清晰工作台',classic:'经典布局'})}
   ${choices('density','表格行距','紧凑模式在同一屏显示更多材料行。',{comfortable:'舒适',compact:'紧凑'})}</section>
   <h3 class="pref-section-title">键盘操作</h3><div class="pref-group shortcuts">${[['保存工程','Ctrl + S'],['查找材料或管号','Ctrl + F'],['打开或关闭设置','Ctrl + ,'],['同列下一行','Enter'],['同列上一行','Shift + Enter'],['返回工作区','Esc']].map(([label,k])=>`<div><span>${label}</span><kbd>${k}</kbd></div>`).join('')}</div>`;
 }
 function log(){
  return `<section class="pref-group pref-log"><div class="pref-log-bar"><strong>版本记录</strong><div class="grow"></div>${button('releases','全部发布','external','plain')+button('check','检查更新','check','primary')}</div><div id="release-state"></div><div id="new-release" hidden></div>${changelog()}
   <article class="release-block"><h3>版本 2.0</h3><p>增加 DBF 旧工程导入、逐管追溯、待补清单及配套核对，支持附表复算和旧 CAD 文本输出。</p></article></section>`;
 }
 const pages={about:['关于','about',about],general:['常规','general',general],log:['更新内容','log',log]};
 function message(text,bad=false){
  const status=get('#pref-message');
  if(status){status.hidden=!text;status.classList.toggle('is-error',bad);status.textContent=text;}
 }
 async function memory(){
  const total=get('#memory-total'),detail=get('#memory-detail');if(!total||!activePage())return;
  if(!api){detail.textContent='在桌面程序中显示主程序和渲染进程的工作集。';return}
  try{
   const usage=await send('memory');if(!total.isConnected)return;
   const asMiB=v=>(v/1048576).toFixed(1)+' MiB';
   total.textContent=asMiB(usage.bytes);
   detail.textContent='主程序 '+asMiB(usage.host)+(usage.complete?'　·　WebView2 '+asMiB(Math.max(0,usage.bytes-usage.host)):'　·　子进程不可用')+'　·　工作集估算';
   total.title=usage.count+' 个进程的工作集合计。共享内存可能重复计入，每 5 秒刷新。';
  }catch{detail.textContent='暂时无法读取进程信息。';total.textContent='—'}
 }
 function view(name){
  clearInterval(memTimer);active=Object.hasOwn(pages,name)?name:'about';
  const [title,,body]=pages[active];
  root.innerHTML=`<div class="pref-header">${button('back','返回工程','arrow','plain')}<span></span><strong>设置</strong><div class="grow"></div><kbd>Esc</kbd></div>
  <div class="pref-container"><div class="pref-grid"><aside class="pref-nav" aria-label="设置分类">
   ${['general','about','log'].map(k=>`<button type="button" data-pref="${k}" ${k===active?'aria-current="page"':''}>${svg(pages[k][1],18)}${pages[k][0]}</button>`).join('')}
  </aside><div class="pref-main"><h1 tabindex="-1">${title}</h1>
  <div role="status" id="pref-message" hidden></div>${body()}</div></div></div>`;
  message(!api?'当前为页面预览，运行状态和系统选项请在桌面程序中使用。':warning,!!warning);
  updateStatus();
  if(active==='about'){memory();memTimer=setInterval(()=>{if(!document.hidden)memory()},5000)}
  get('h1').focus({preventScroll:true});
 }
 function open(name='about'){
  if(!activePage()){returnTo=document.activeElement;document.activeElement?.blur();work.inert=true;root.hidden=false}
  view(name);
 }
 function close(){
  clearInterval(memTimer);root.hidden=true;work.inert=false;
  if(returnTo?.isConnected)returnTo.focus({preventScroll:true});else document.getElementById('tc-settings-button')?.focus();
 }
 async function changeSetting(el){
  if(prefBusy)return;
  const key=el.dataset.option,value=el.dataset.value??!prefs[key];
  if(prefs[key]===value)return;
  prefBusy=true;el.disabled=true;message('');
  try{
   if(api)prefs=await send('preference',{key,value});
   else{
    prefs[key]=value;
    localStorage.setItem('tc.appearance',JSON.stringify({density:prefs.density,appearance:prefs.appearance}));
   }
   apply();
   root.querySelectorAll('[data-option="'+key+'"]').forEach(b=>{
    if(b.dataset.value)b.setAttribute('aria-pressed',String(b.dataset.value===value));else b.setAttribute('aria-checked',String(value));
   });
   if(key==='autoUpdate'){
    if(!value&&fromAutomatic){++updateSeq;busy='';ready=false;release=null;notice='已关闭自动更新。';failed=false;updateStatus()}
    schedule(!!value);
   }
  }finally{el.disabled=false;prefBusy=false}
 }
 function schedule(force=false){
  clearTimeout(autoTimer);
  if(!api||testing||!prefs.autoUpdate||!installed)return;
  const day=86400000,last=Date.parse(prefs.lastCheck);
  const left=force||!Number.isFinite(last)?0:Math.min(day,Math.max(0,last+day-Date.now()));
  autoTimer=setTimeout(async()=>{
   if(!prefs.autoUpdate)return;
   if(!busy&&!ready)await check(true);
   if(prefs.autoUpdate)autoTimer=setTimeout(()=>schedule(),day);
  },left);
 }
 async function check(automatic=false,download=false){
  if(!api||busy||automatic&&!prefs.autoUpdate||ready)return;
  const request=++updateSeq;fromAutomatic=automatic;failed=false;
  busy=download?'download':'check';notice=download?'正在下载并验证发布签名…':'正在连接 GitHub 检查正式版…';updateStatus();
  try{
   const result=await send(download?'downloadUpdate':'checkUpdates',{automatic});
   if(request!==updateSeq)return;
   release=result.release;ready=!!result.ready;prefs.lastCheck=result.checkedAt||prefs.lastCheck;busy='';
   const when=date(prefs.lastCheck);
   if(ready)notice='版本 '+release.version+' 已通过校验，将在正常退出后安装。';
   else if(release?.available){
    notice='发现新版本 '+release.version+(release.canInstall&&installed?'':'，请从发布页更新。');
    if(automatic&&prefs.autoUpdate&&release.canInstall&&installed)return check(true,true);
   }else notice='当前已是最新正式版'+(when?'　·　'+when:'');
  }catch(e){
   if(request!==updateSeq)return;
   failed=true;notice=e.message||'检查失败，请稍后重试。';
  }finally{
   if(request===updateSeq){busy='';updateStatus()}
  }
 }
 async function action(id){
  if(Object.hasOwn(pages,id)){view(id);return}
  if(id==='back'){close();return}
  if(id==='memory')return memory();
  if(id==='check')return check();
  if(id==='download')return check(false,true);
  if(id==='releases')return send('link',{key:'releases'});
  if(id==='cancel-update'){
   ++updateSeq;busy='';ready=false;failed=false;notice='已取消本次更新。';
   await send('cancelUpdate');updateStatus();return;
  }
  if(id==='install'&&ready){await save();await send('exit');return}
  const box=get('#remove-confirm');
  if(id==='uninstall'){
   box.hidden=false;
   box.innerHTML=installed?
    noteHtml('将先保存工程并退出，再打开系统卸载程序。工程和备份将保留在本机。')+button('cancel-remove','取消','', 'plain')+button('confirm-remove','保存并打开卸载程序','','danger'):
    noteHtml('此目录没有卸载程序。免安装版可在退出并备份工程后移除程序目录。')+button('cancel-remove','知道了','','plain');
   box.scrollIntoView({block:'nearest'});get('[data-pref=cancel-remove]').focus({preventScroll:true});return;
  }
  if(id==='cancel-remove'){box.hidden=true;get('[data-pref=uninstall]').focus({preventScroll:true});return}
  if(id==='confirm-remove'&&installed&&!requested){
   requested=true;try{await save();await send('uninstall')}finally{requested=false}
  }
 }
 const noteHtml=text=>'<p>'+esc(text)+'</p>';
 root.addEventListener('click',async ev=>{
  const el=ev.target.closest('button');if(!el||el.disabled)return;
  try{
   if(el.dataset.link)await send('link',{key:el.dataset.link});
   else if(el.dataset.option)await changeSetting(el);
   else await action(el.dataset.pref);
  }catch(e){message(e.message||String(e),true)}
 });
 root.addEventListener('keydown',e=>{
  if(e.key==='Escape'){
   e.preventDefault();e.stopPropagation();
   if(get('#remove-confirm:not([hidden])'))action('cancel-remove');else close();
  }
 });
 return {init,open,close,header,svg,mark,activePage,begin:()=>{if(warning)inform(warning,true);schedule()}};
}
